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

/// What reached Spot in 55-a battle 3 until F1764, by frame: the draw before it, whether it missed,
/// and his HP after it. His heals, which give him `spot_t_1` at their impact, are the rows whose HP
/// is the maximum. The first came at F935, the last at F1619.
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

#[test]
fn the_heals_of_spot_give_the_hits_and_draws_of_the_capture() {
    let (data, prefabs) = &*DATA;
    let operation = |stamp, op, direction| Operation {
        stamp,
        op,
        card: 1,
        tile: GridPosition { row: 2, col: 2 },
        direction,
    };
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: SPOT.into(),
            phase: 1,
            level: 55,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        operations: vec![operation(1092616182, 0, 1), operation(1106457380, 2, 0)],
    };
    let run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    let mut b = BattleController::new(78182649);
    b.record_trace();
    b.start_game(Arc::new(run));
    while b.fixed_frame_cnt() < 1664 {
        b.on_tick(|_, _| {});
    }
    // The probe stunned him for a second at F1665, before the poll of his state (#775506).
    let (spot, _) = b.operators().next().unwrap();
    let stun = Buff {
        lifetime: Some(Fp::from(1)),
        ..stunning()
    };
    b.add_buff(spot, None, stun).unwrap();
    while b.fixed_frame_cnt() < 1764 {
        b.on_tick(|_, _| {});
    }
    let unit = b.instance_uid(spot);
    let (mut hits, mut drawn) = (Vec::<Hit>::new(), None);
    let (mut sources, mut hp) = (Vec::new(), 0);
    for r in b.trace().unwrap() {
        match r.event {
            Event::Draw { value, .. } => assert_eq!(
                drawn.replace((f64::from_bits(value) as f32).to_bits()),
                None
            ),
            Event::Panel { uid, hp: born, .. } if uid == unit => hp = born,
            Event::Hp { uid, after, .. } if uid == unit => hp = after,
            Event::Modify {
                uid,
                source,
                target_type: 0,
                applied,
                reason,
                ..
            } if uid == unit => {
                assert_eq!(reason, if applied == 0 { 2 } else { 0 });
                hits.push((r.frame, drawn.take(), applied == 0, hp));
                if r.frame == 1707 {
                    sources.push(source);
                }
            }
            _ => {}
        }
    }
    assert_eq!(hits, HITS);
    // #782195 and #782202: the two of F1707 came from 126, then 127, when he was 123.
    assert_eq!(sources, [unit + 3, unit + 4]);
}

/// A buff that does nothing but these nodes.
pub(super) fn passive(key: &str, event: BuffEvent, acts: Vec<Act>) -> AbilityBuff {
    with(buff(key, &[]), &[(event, acts)])
}

/// The nodes of each event of a template.
type Raw = Vec<(BuffEvent, Vec<Act>)>;

/// The nodes of the template switch_mode.
fn holding(mode: usize) -> Raw {
    vec![
        (BuffEvent::BuffStart, vec![switch_mode(Some(mode), false)]),
        (BuffEvent::BuffFinish, vec![switch_mode(None, false)]),
    ]
}

/// Those of gyuki_e_muso, for a next buff without modifiers whose start has these nodes.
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

/// The same with a heal of this share of the maximum.
fn reborn(share: i32, next: &str) -> Raw {
    outliving(next, vec![heal(share as f32)])
}

/// The buffs of `id` in their order.
pub(super) fn uids(b: &BattleController, id: InstanceId) -> Vec<u32> {
    b.unit(id).buffs.clone().begin_walk().to_vec()
}

/// Those that last and have this key.
pub(super) fn keyed(b: &BattleController, id: InstanceId, key: &str) -> Vec<u32> {
    let mut uids = uids(b, id);
    let buffs = &b.unit(id).buffs;
    uids.retain(|&uid| !buffs.is_finished(uid) && buffs.data(uid).unwrap().key == key);
    uids
}

/// The nodes of the buffs of `id` that act and have any.
fn acting(b: &BattleController, id: InstanceId) -> Vec<Lists> {
    let buffs = &b.unit(id).buffs;
    let acting = uids(b, id).into_iter().filter(|&uid| buffs.acts(uid));
    let lists = acting.filter_map(|uid| buffs.lists(uid).cloned());
    lists.filter(|lists| !lists.is_empty()).collect()
}

/// An attack gives SP at its spell (2692570), whatever becomes of its hit. In 92-p56a battle 0 an
/// evaded hit gives them to the unit that it was for (#25113-25126).
#[test]
fn an_evaded_hit_of_a_skill_gives_its_attacker_sp() {
    let mut input = input(&[(STEWARD, 1, (1, 2), 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() == 1
    });
    let steward = b.operators().next().unwrap().0;
    let enemy = b.enemies().next().unwrap().0;
    let evade = passive("evade", BuffEvent::TakeDamage, vec![evade("MAGICAL", 1.)]);
    b.put(enemy, None, evade);
    let hp = b.unit(enemy).hp;
    let launches = |b: &BattleController| {
        let rows = b.trace().unwrap().iter();
        rows.filter(|r| matches!(r.event, Event::Launch { .. }))
            .count()
    };
    let cancels = |b: &BattleController| {
        let rows = b.trace().unwrap().iter();
        rows.filter(|r| {
            matches!(
                r.event,
                Event::Modify {
                    applied: 0,
                    reason: 2,
                    ..
                }
            )
        })
        .count()
    };
    let sp = |b: &BattleController| b.unit(steward).sp.value();
    for count in 1..=3 {
        assert_eq!(sp(&b), Fp::from(count - 1));
        advance_until(&mut b, |b| launches(b) == count as usize);
        assert_eq!(sp(&b), Fp::from(count));
        advance_until(&mut b, |b| cancels(b) == count as usize);
        assert_eq!((sp(&b), b.unit(enemy).hp), (Fp::from(count), hp));
    }
}

const BUBBLE: &str = "char_381_bubble";
const STEWARD: &str = "char_210_stward";

/// The first heal of Spot, who has his talent, three ticks before it reaches Bubble.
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

/// What the next ticks bring to the unit with this UID.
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

#[test]
fn a_heal_gives_its_buff_before_it_acts_whatever_it_heals() {
    let (mut b, spot, bubble) = heal_in_flight();
    let [source, uid] = [spot, bubble].map(|id| b.instance_uid(id));
    let given = format!("spot_t_1 of {source}");
    let mut full = b.clone();
    full.unit_mut(bubble).hp = b.unit(bubble).max_hp();
    let mut free = b.clone();
    let flag = flagged("free", Flag::HealFree);
    free.add_buff(bubble, None, flag).unwrap();
    for (b, after) in [
        (&mut b, &["hp"][..]),
        (&mut full, &["hp"]),
        (&mut free, &["cancel"]),
    ] {
        let mut expected = vec![given.as_str()];
        expected.extend(after);
        assert_eq!(arrivals(b, uid), expected);
        assert_eq!(acting(b, bubble).len(), 1);
        // Another one with its key waits.
        let same = b.add_buff(bubble, None, buff("spot_t_1", &[])).unwrap();
        assert!(!b.unit(bubble).buffs.acts(same.unwrap().uid));
    }
}

#[test]
fn a_heal_whose_operator_has_left_comes_without_the_buff() {
    // 93-p56b battle 0 has the withdrawal (F1696-1699). Both detach the ability (3094C64).
    for reason in [Reason::Withdraw, Reason::HpZero] {
        let (mut b, spot, bubble) = heal_in_flight();
        if let Reason::HpZero = reason {
            b.unit_mut(spot).hp = Fp::from(0);
        }
        b.finish_me(spot, reason);
        let uid = b.instance_uid(bubble);
        assert_eq!(arrivals(&mut b, uid), ["hp"]);
    }
}

#[test]
fn a_heal_leaves_another_unit_in_the_place_of_its_target_alone() {
    let (mut b, spot, bubble) = heal_in_flight();
    let next = b.character(spot).clone();
    b.finish_me(bubble, Reason::Withdraw);
    assert_eq!(
        b.allocate(PlayerSide::Default, Some(bubble), "Character"),
        bubble
    );
    b.born(bubble, |b, id| b.place_character(id, next));
    let uid = b.instance_uid(bubble);
    assert!(arrivals(&mut b, uid).is_empty());
}

#[test]
fn a_passive_without_a_group_acts_beside_a_buff_with_its_key() {
    for (grouped, count) in [(false, 2), (true, 1)] {
        let (mut b, _, bubble) = heal_in_flight();
        let nodes = vec![if_flies(), atk_scale(1.)];
        let mut passive = passive("spot_t_1", BuffEvent::CalculateDamage, nodes);
        passive.edit().alone = !grouped;
        b.put(bubble, Some(bubble), passive);
        run_for(&mut b, 10);
        assert_eq!(acting(&b, bubble).len(), count);
    }
}

#[test]
fn bubble_weakens_whoever_hits_her_as_long_as_it_is_an_object() {
    let mut input = input(&[(BUBBLE, 1, (2, 2), 1)]);
    input.squad[0].phase = 1;
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() == 1
    });
    let bubble = b.operators().next().unwrap().0;
    let enemy = b.enemies().next().unwrap().0;
    let atk = b.unit(enemy).atk();
    let hit = |b: &mut BattleController, source| {
        let from = b.trace().unwrap().len();
        struck(b, source, bubble, Fp::from(300), DamageType::Physical);
        let buffs = buffs(b);
        let mut rows = b.trace().unwrap()[from..].iter();
        rows.any(|r| matches!(&r.event, Event::BuffOn { buff: buff @ 1.., .. } if buffs[buff].1 == "bubble_t_1[atk_down]"))
    };
    let mut gone = b.clone();
    assert!(!hit(&mut gone, None));

    // A free target is none for VertifyTarget (2B2565C).
    let mut free = b.clone();
    let flag = flagged("free", Flag::Invincible);
    free.add_buff(enemy, None, flag).unwrap();
    assert!(!hit(&mut free, Some(enemy)));

    // The hit itself can be cancelled: 27C4694 goes on to 27C46FC.
    let flag = flagged("free", Flag::Invincible);
    b.add_buff(bubble, None, flag).unwrap();
    let mut dead = b.clone();
    let weak = atk * (Fp::from(1) + Fp::from_float(-0.05));
    for _ in 0..2 {
        assert!(hit(&mut b, Some(enemy)));
        assert_eq!(b.unit(enemy).atk(), weak);
    }

    // One that has died is still an object, for a second (274D45C asks for nothing else).
    dead.unit_mut(enemy).hp = Fp::from(0);
    dead.finish_me(enemy, Reason::HpZero);
    assert!(hit(&mut dead, Some(enemy)));
    assert_eq!(dead.unit(enemy).atk(), weak);
    run_for(&mut dead, 60);
}

#[test]
fn rangers_scales_his_attack_on_flyers_only() {
    // 93-p56b battle 1: 269 ATK, 1.5 times that before the 50 DEF of a drone (#441851, #514765,
    // #533066).
    let mut input = input(&[(RANG, 1, (5, 4), 2)]);
    input.squad[0].level = 30;
    input.operations[0].stamp = 1096810482;
    let (data, prefabs) = &*DATA;
    let run = Run::load(data, "main_00-04", prefabs, &input).unwrap();
    let mut b = start(run);
    let mut hits = BTreeSet::new();
    while hits.len() < 3 {
        assert!(b.fixed_frame_cnt() < 4000, "{hits:?}");
        let from = b.trace().unwrap().len();
        b.on_tick(|_, _| {});
        let Some((rangers, _)) = b.operators().next() else {
            continue;
        };
        let shooter = b.instance_uid(rangers);
        for r in &b.trace().unwrap()[from..] {
            match r.event {
                Event::Modify {
                    uid,
                    target_type: 0,
                    source,
                    amount,
                    ..
                } if source == shooter => {
                    let mut enemies = b.enemies().map(|(id, _)| id);
                    let enemy = enemies.find(|&id| b.instance_uid(id) == uid).unwrap();
                    hits.insert((b.on_ground(enemy), amount));
                }
                _ => {}
            }
        }
    }
    let native = [
        (false, 1_518_270_939_136),
        (true, 940_597_837_824),
        (true, 1_155_346_202_624),
    ];
    assert_eq!(hits.into_iter().collect::<Vec<_>>(), native);
}

/// Entity.alive of both, as AuraAbility.OnTriggerEnter2D (3071720) and the validator ask for it. A
/// hit can take the last HP between the state update and the physics of one frame.
#[test]
fn an_aura_needs_two_living_operators() {
    let mut input = input(&[("char_201_moeshd", 330, (3, 5), 3), (RANG, 690, (4, 5), 2)]);
    input.squad[0].phase = 1;
    let (data, prefabs) = &*DATA;
    for (dead, entered) in [(None, 1), (Some(0), 0), (Some(1), 0)] {
        let mut b = start(Run::load(data, "main_01-01", prefabs, &input).unwrap());
        while b.fixed_frame_cnt() < 690 {
            b.on_tick(|b, event| {
                if b.fixed_frame_cnt() == 690
                    && matches!(event, TickEvent::Phase(Phase::PhysicsAndDialog))
                {
                    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
                    assert_eq!(ids.len(), 2);
                    if let Some(dead) = dead {
                        b.unit_mut(ids[dead]).hp = Fp::from(0);
                    }
                }
            });
        }
        let on = |r: &&Record| r.frame == 690 && matches!(r.event, Event::BuffOn { buff: 1.., .. });
        assert_eq!(b.trace().unwrap().iter().filter(on).count(), entered);
    }
}

/// Croissant at F700 with Rangers, whom her aura has entered.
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

/// The keys of the buffs that `act` starts, with their UIDs.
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

/// 2BCB9F4: what the talents of a mode change goes and comes with it, whatever attribute it is, and the HP keep their
/// share. Loading let them change only ATK (stage/prefab/talent.rs `passive`).
#[test]
fn a_talent_of_a_mode_can_change_the_hp() {
    let more = |key: &str, by| buff(key, &[(Attribute::MaxHp, Op::Multiplier, by)]);
    let (mut b, id, _) = edited_neighbours(|run| {
        for (mode, own) in [(0, more("double", 1.)), (1, more("more", 0.5))] {
            let op = &mut run.squad[0];
            let talent = op
                .combat
                .passive_talent(Some(mode), true, vec![with(own, &[])]);
            op.talents.push(talent);
        }
        learn(run);
    });
    let hp = |b: &BattleController| (b.unit(id).hp, b.unit(id).max_hp());
    let (_, double) = hp(&b);
    let share = |by| double * by / Fp::from(4);
    assert_eq!(b.unit(id).mode, 0);
    b.unit_mut(id).hp = share(Fp::from(1));
    b.switch_ability_mode(id, 1, true, false, false);
    assert_eq!(hp(&b), (share(Fp::from_float(0.75)), share(Fp::from(3))));
    b.switch_ability_mode(id, 0, true, false, false);
    assert_eq!(hp(&b), (share(Fp::from(1)), double));
}

/// It knows whom it has entered by the allocation (7F997A4), so another in the same place is new.
#[test]
fn an_aura_enters_another_unit_in_the_place_of_one_that_has_left() {
    let (mut b, _, rangers) = neighbours();
    let mut next = b.character(rangers).clone();
    next.unit.buffs = Default::default();
    b.finish_me(rangers, Reason::Withdraw);
    assert_eq!(
        b.allocate(PlayerSide::Default, Some(rangers), "Character"),
        rangers
    );
    b.born(rangers, |b, id| b.place_character(id, next));
    let started = started(&mut b, |b| run_for(b, 1));
    assert_eq!(started, [(3, "moeshd_t_1[aura]".into())]);
}

/// Equal sides skip isTargetFree (2B25650).
#[test]
fn an_aura_enters_an_invincible_ally() {
    let (mut b, croissant, rangers) = neighbours();
    b.add_buff(rangers, None, flagged("free", Flag::Invincible))
        .unwrap();
    b.switch_mode(croissant, 1).unwrap();
    let started = started(&mut b, |b| run_for(b, 1));
    assert_eq!(started, [(5, "moeshd_t_1[aura]".into())]);
}

/// OnTriggerEnter2D 3071648 checks isAllyTargetFree. A rejection is retried at tick ten.
#[test]
fn an_aura_retries_an_ally_that_was_free_as_they_met() {
    let (mut b, croissant, rangers) = neighbours();
    let free = |b: &mut BattleController| {
        let free = flagged("free", Flag::AllyTargetFree);
        b.add_buff(rangers, None, free).unwrap().unwrap()
    };
    let has = |b: &BattleController| {
        let mut buffs = b.unit(rangers).buffs.iter();
        buffs.any(|buff| buff.data.key == "moeshd_t_1[aura]")
    };
    // The one that has entered stays.
    let flag = free(&mut b);
    run_for(&mut b, 5);
    assert!(has(&b));
    b.switch_mode(croissant, 1).unwrap();
    assert!(!has(&b));
    run_for(&mut b, 5);
    assert!(b.remove_buff(flag));
    run_for(&mut b, 4);
    assert!(!has(&b));
    run_for(&mut b, 1);
    assert!(has(&b));
    // That of the next mode meets it anew.
    b.switch_mode(croissant, 0).unwrap();
    run_for(&mut b, 1);
    assert!(has(&b));
}

/// NewBuff finishes the others (274D540) before it allocates the buff (274D5F4-608), so the talents
/// of the mode that comes back have the lower UIDs.
#[test]
fn the_finish_before_a_new_buff_numbers_its_buffs_first() {
    let (mut b, croissant, _) = neighbours();
    let mode = buff("mode", &[]);
    b.put(croissant, None, with(mode, &holding(1)));
    assert!(b.remove_buff_by_key(croissant, "mode"));
    let started = started(&mut b, |b| {
        b.add_buff(croissant, None, buff("probe", &[])).unwrap();
    });
    let keys = [(5, "moeshd_t_1[self]".into()), (6, "probe".into())];
    assert_eq!(started, keys);
}

/// Croissant in mode 1 by a buff whose end leaves her HP within the tolerance, and what follows it.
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

/// A buff that holds a mode still holds it in all that its end brings about (2741AA4-AAC): its switch
/// back comes with its finish, which numbers the buffs of the default mode after that of the attempt.
#[test]
fn a_mode_outlasts_the_attempt_that_the_end_of_its_buff_brings() {
    let (mut b, croissant, rows) = end_of_a_mode(true);
    assert_eq!(rows, ["off mode", "on next", "off kept"]);
    assert_eq!(b.unit(croissant).mode, 1);
    let started = started(&mut b, |b| b.finish_buffs(croissant));
    let buffs = buffs(&b);
    let last = b.trace().unwrap().iter().filter_map(|r| match &r.event {
        Event::BuffOn {
            buff: buff @ 1.., ..
        } if buffs[buff].1 == "next" => Some(*buff),
        _ => None,
    });
    let next = last.last().unwrap();
    assert_eq!(started, [(next + 1, "moeshd_t_1[self]".into())]);
    assert_eq!(b.unit(croissant).mode, 0);
}

/// Without one that averts it, Clear finishes the buff in its turn (275A540, 275AAE4), once the state
/// machine has stopped. Its second mark has a row as well, as no nodes before its finish have been told of
/// the first (2741A78). The rest is as in the withdrawal of 93-p56b battle 4 #1718125-68.
#[test]
fn a_mode_goes_back_only_with_the_buffs_of_a_unit_that_its_end_kills() {
    let (_, _, rows) = end_of_a_mode(false);
    let expected = [
        "off mode",
        "zero",
        "die",
        "off mode",
        "on moeshd_t_1[self]",
        "off moeshd_t_1[self]",
    ];
    assert_eq!(rows, expected);
}

/// OnBeforeTrySetHpZero finishes the other buffs that have ended (276BC5C) before the HP is written
/// (27BD9DC). Their second update after it would take from the 1 HP, which the heal of the shipped
/// buff hides.
#[test]
fn the_ended_buffs_finish_before_the_attempt_writes_the_hp() {
    let (mut b, croissant, _) = neighbours();
    let kept = reborn(0, "next");
    b.put(croissant, None, with(buff("kept", &[]), &kept));
    let larger = |key| buff(key, &[(Attribute::MaxHp, Op::Addition, 1e9)]);
    b.add_buff(croissant, None, larger("first")).unwrap();
    b.add_buff(croissant, None, larger("second")).unwrap();
    assert!(b.remove_buff_by_key(croissant, "second"));
    b.unit_mut(croissant).hp = Fp::from_raw(50000);
    assert!(b.remove_buff_by_key(croissant, "first"));
    let unit = b.unit(croissant);
    assert!(unit.buffs.iter().any(|buff| buff.data.key == "next"));
    assert_eq!(unit.hp, Fp::from(1));
    let max = unit.max_hp();
    assert_ne!(unit.hp / max * max, unit.hp);
}

/// What each NewBuff that ends within `act` returns, 0 for none.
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

/// The rows of the buffs and of the HP of `id` that `act` writes.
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

/// RemoveBuffs 274EAF8 marks every buff with the key (274ED24-28). In 93-p56b battle 0 Spot has two
/// of his own talent at F4499.
#[test]
fn a_removal_by_key_ends_every_buff_with_it() {
    let mut b = captured_battle(
        12,
        "stage main_01-01
run seed=78182649
member 2147483784 char_381_bubble 1 1 0 0 0 7
member 2147483796 char_284_spot 1 55 0 0 0 7
member 2147483652 char_503_rang 0 30 0 0 -1 0
op 412ffff5 0 2147483784 3 5 3
op 41fd5546 0 2147483796 3 6 3
op 42555548 2 2147483796 3 6 0
op 42624436 1 2147483796 3 6 0
op 427d5546 0 2147483652 2 6 3
op 4301fff8 0 2147483796 3 6 3
op 4312aaa2 2 2147483796 3 6 0
",
    );
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 4499);
    let spot = b.operators().find(|&(id, _)| b.instance_uid(id) == 128);
    let spot = spot.unwrap().0;
    let rows = changes(&mut b, spot, |b| {
        assert!(b.remove_buff_by_key(spot, "spot_t_1"));
        assert!(!b.remove_buff_by_key(spot, "spot_t_1"));
    });
    let base = b
        .trace()
        .unwrap()
        .iter()
        .find_map(|r| match r.event {
            Event::State {
                from: 0,
                to: 1,
                buffs,
                ..
            } => Some(buffs),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        rows,
        [format!("off {}", base + 114), format!("off {}", base + 115)]
    );
    let mut buffs = b.unit(spot).buffs.iter();
    assert!(buffs.all(|buff| buff.data.key != "spot_t_1"));
}

/// The next one of the key acts between the two ends (2742010): its attributes come and go.
#[test]
fn the_next_buff_of_a_key_acts_until_the_removal_reaches_it() {
    let (mut b, croissant, _) = neighbours();
    let max = b.unit(croissant).max_hp();
    b.unit_mut(croissant).hp = max;
    let twice = buff("one", &[(Attribute::MaxHp, Op::Multiplier, 1.)]);
    let half = buff("one", &[(Attribute::MaxHp, Op::Multiplier, -0.5)]);
    b.put(croissant, None, with(twice, &[]));
    b.put(croissant, None, with(half, &[]));
    let first = uids(&b, croissant);
    let [.., first, second] = first[..] else {
        panic!("{first:?}")
    };
    assert_eq!(b.unit(croissant).hp, max * Fp::from(2));
    let rows = changes(&mut b, croissant, |b| {
        assert!(b.remove_buff_by_key(croissant, "one"));
    });
    let hp = |hp: Fp| format!("hp {}", hp.raw_value());
    let expected = [
        format!("off {first}"),
        hp(max),
        hp(max / Fp::from(2)),
        format!("off {second}"),
        hp(max),
    ];
    assert_eq!(rows, expected);
}

/// It goes over a copy of the list: one that comes meanwhile stays, here that of an attempt.
#[test]
fn a_removal_by_key_leaves_a_buff_that_comes_in_it() {
    let (mut b, croissant, _) = neighbours();
    let kept = reborn(1, "one");
    b.put(croissant, None, with(buff("kept", &[]), &kept));
    let larger = buff("one", &[(Attribute::MaxHp, Op::Addition, 1e6)]);
    b.put(croissant, None, with(larger, &[]));
    b.put(croissant, None, with(buff("one", &[]), &[]));
    let uids = uids(&b, croissant);
    b.unit_mut(croissant).hp = Fp::from_raw(50000);
    assert!(b.remove_buff_by_key(croissant, "one"));
    let left = keyed(&b, croissant, "one");
    assert_eq!(left, [uids.last().unwrap() + 1]);
}

/// The first end can kill, and Clear then ends all, that one as well as it is not marked yet (2741AA4-AAC).
#[test]
fn a_unit_can_die_in_a_removal_by_key() {
    let (mut b, croissant, _) = neighbours();
    let larger = buff("one", &[(Attribute::MaxHp, Op::Addition, 1e6)]);
    b.put(croissant, None, with(larger, &[]));
    b.put(croissant, None, with(buff("one", &[]), &[]));
    let uids = uids(&b, croissant);
    let [talent, first, second] = uids[..] else {
        panic!("{uids:?}")
    };
    b.unit_mut(croissant).hp = Fp::from_raw(50000);
    let rows = changes(&mut b, croissant, |b| {
        assert!(b.remove_buff_by_key(croissant, "one"));
    });
    assert_eq!(rows[0], format!("off {first}"));
    let ends = rows.iter().filter(|row| row.starts_with("off"));
    let expected = [first, talent, first, second].map(|uid| format!("off {uid}"));
    assert_eq!(ends.collect::<Vec<_>>(), expected.each_ref());
    assert_eq!(b.operators().count(), 1);
}

/// AddModifier reports the flags of a buff that takes over (26FD7C4), after the end of the one
/// before it (2741AAC), which so finishes at once (276CFB8).
#[test]
fn a_flag_that_takes_over_finishes_the_buff_before_it() {
    let (mut b, croissant, _) = neighbours();
    for flagged in [false, true] {
        let next = if flagged {
            stunning()
        } else {
            buff("stun", &[])
        };
        let first = Buff {
            lifetime: Some(b.delta_play_time_fp()),
            ..next.clone()
        };
        b.put(croissant, None, with(first, &[]));
        b.put(croissant, None, with(next, &[]));
        b.tick_buffs(croissant, FIXED_DELTA_TIME_FP);
        assert_eq!(keyed(&b, croissant, "stun").len(), 1);
        assert_eq!(!b.unit(croissant).buffs.has_ended(), flagged);
        assert!(b.remove_buff_by_key(croissant, "stun"));
        b.finish_buffs(croissant);
    }
}

/// A walk within another one goes over the same copy of the list (8C9C594, 8C9C9D4). So Clear marks
/// no end for a buff that has come since its unit began to count its buffs down: here that of an
/// attempt without a heal. No capture has one, but #1718166 shows the same of a buff of the walk of
/// Clear itself.
#[test]
fn a_death_within_the_walk_over_the_buffs_ends_none_that_came_in_it() {
    let (mut b, croissant, _) = neighbours();
    let kept = reborn(0, "next");
    b.put(croissant, None, with(buff("kept", &[]), &kept));
    for key in ["first", "second"] {
        let larger = Buff {
            lifetime: Some(Fp::from(1)),
            ..buff(key, &[(Attribute::MaxHp, Op::Addition, 1e9)])
        };
        b.add_buff(croissant, None, larger).unwrap();
    }
    // Both ends leave less than the tolerance: that of this HP, and that of the 1 HP after it.
    b.unit_mut(croissant).hp = Fp::from_raw(50000);
    let ends = |mut b: BattleController, act: &dyn Fn(&mut BattleController)| {
        let from = b.trace().unwrap().len();
        let next = started(&mut b, act);
        assert_eq!(next[0].1, "next");
        let rows = &b.trace().unwrap()[from..];
        assert!(rows.iter().any(|r| matches!(r.event, Event::HpZero { .. })));
        let off = |r: &&Record| matches!(r.event, Event::BuffOff { buff, .. } if buff == next[0].0);
        rows.iter().filter(off).count()
    };
    let by_key = |b: &mut BattleController| {
        assert!(b.remove_buff_by_key(croissant, "first"));
        assert!(b.remove_buff_by_key(croissant, "second"));
    };
    assert_eq!(ends(b.clone(), &by_key), 1);
    for _ in 0..30 {
        b.tick_buffs(croissant, FIXED_DELTA_TIME_FP);
    }
    assert_eq!(
        ends(b, &|b| b.tick_buffs(croissant, FIXED_DELTA_TIME_FP)),
        0
    );
}

/// The buffs of the talents of a mode come by NewBuff too.
#[test]
fn a_talent_of_the_new_mode_finishes_the_ended_buffs() {
    let (mut b, croissant, _) = neighbours();
    let ended = b
        .add_buff(croissant, None, buff("ended", &[]))
        .unwrap()
        .unwrap();
    assert!(b.remove_buff(ended));
    assert!(b.switch_mode(croissant, 1).unwrap());
    assert!(!b.unit(croissant).buffs.has_ended());
}

/// Buffs of one key on one unit, whoever gives them: the first acts, the others wait, and the end of
/// one hands over (274E910, 2742010). A withdrawal ends them all without that (275A53C).
#[test]
fn the_buffs_of_an_aura_and_of_a_mode_wait_for_others_with_their_key() {
    let mut input = input(&[("char_201_moeshd", 330, (3, 5), 3), (RANG, 690, (4, 5), 2)]);
    input.squad[0].phase = 1;
    let withdrawal = Operation {
        stamp: (900f32 / 30.).to_bits(),
        op: 1,
        ..input.operations[0]
    };
    input.operations.push(withdrawal);
    let (data, prefabs) = &*DATA;
    let mut b = start(Run::load(data, "main_01-01", prefabs, &input).unwrap());
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 700);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    let [croissant, rangers] = ids[..] else {
        panic!("{ids:?}")
    };
    // The probabilities of those that act; that of the other buffs is 1.
    let chances = |b: &BattleController| {
        [croissant, rangers].map(|id| {
            let buffs = &b.unit(id).buffs;
            let acting = uids(b, id).into_iter().filter(|&uid| buffs.acts(uid));
            let chances = acting.filter_map(|uid| {
                buffs.lists(uid)?.get(&BuffEvent::TakeDamage)?;
                b.boards.get(buffs.board(uid)?).number("prob")
            });
            chances.collect::<Vec<_>>()
        })
    };
    let other = |b: &mut BattleController, id, key: &str, seconds: Option<i32>| {
        let other = passive(key, BuffEvent::TakeDamage, vec![evade("PHYSICAL", 1.)]);
        let other = match seconds {
            Some(seconds) => other.lasts(seconds as f32),
            None => other,
        };
        b.put(id, None, other);
    };
    let uids = ids.iter().map(|&id| b.instance_uid(id));
    let uids: Vec<_> = uids.collect();
    let (own, aura) = ("moeshd_t_1[self]", "moeshd_t_1[aura]");
    assert_eq!(chances(&b), [[0.1], [0.05]]);
    other(&mut b, croissant, own, Some(1));
    other(&mut b, rangers, aura, Some(1));
    assert_eq!(chances(&b), [[0.1], [0.05]]);
    b.switch_mode(croissant, 1).unwrap();
    assert_eq!(chances(&b), [[1.], [1.]]);
    run_for(&mut b, 30);
    assert_eq!(chances(&b), [[1.], [1.]]);
    run_for(&mut b, 1);
    assert_eq!(chances(&b), [[0.1], [0.05]]);

    other(&mut b, croissant, own, None);
    other(&mut b, rangers, aura, None);
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 900);
    assert_eq!(b.operators().count(), 1);
    let left = acting(&b, rangers).len();
    assert_eq!(left, 1, "the other one has taken over");
    let left = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::BuffOff { uid, buff } if r.frame == 900 => Some((uid, buff)),
        _ => None,
    });
    // The buff of her second mode, the one behind it, and that of its aura.
    assert_eq!(
        left.collect::<Vec<_>>(),
        [(uids[0], 5), (uids[0], 7), (uids[1], 6)]
    );
}

/// What a hit of `atk` by `source` on `target` records: its amount and what the HP loses, or gains.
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

/// DamageScale 322C0B4 on what the defence and the least share leave, for the hit of 95-p56d #1389453.
/// Each scale rounds down on its own, in the order of the buffs. A heal has no ON_OUTPUT_DAMAGE
/// (27C10A0), and a hit of nobody no source to ask.
#[test]
fn the_scales_of_the_output_follow_the_defence_in_the_order_of_the_buffs() {
    let (first, second) = (4509715456, 4423816192);
    let with = |scales: &[i64]| {
        let (mut b, spot, bubble) = heal_in_flight();
        b.unit_mut(bubble).hp = Fp::from(1000);
        for (at, &scale) in scales.iter().enumerate() {
            // Exact, as the raw value has only the bits of a binary32.
            let nodes = vec![damage_scale(scale as f32 / 2f32.powi(32))];
            let scale = passive(&format!("scale{at}"), BuffEvent::OutputDamage, nodes);
            b.put(spot, Some(spot), scale);
        }
        let def = b.unit(bubble).get(Attribute::Def).raw_value();
        (b, spot, bubble, def)
    };
    use DamageType::{Arts, Heal, Physical};
    let (mut b, spot, bubble, def) = with(&[second]);
    let native = (3737051125248, -3849162552087);
    assert_eq!(
        hit(&mut b, Some(spot), bubble, native.0 + def, Physical),
        native
    );
    let (mut b, spot, bubble, _) = with(&[second]);
    let (least, loss) = hit(&mut b, Some(spot), bubble, 100 << 32, Physical);
    assert_eq!(least, (Fp::from(100) * Fp::from_float(0.05)).raw_value());
    assert_eq!(
        -loss,
        ((i128::from(least) * i128::from(second)) >> 32) as i64
    );
    let (arts, loss) = hit(&mut b, Some(spot), bubble, 100 << 32, Arts);
    assert_eq!(
        -loss,
        ((i128::from(arts) * i128::from(second)) >> 32) as i64
    );
    let (amount, gain) = hit(&mut b, Some(spot), bubble, 100 << 32, Heal);
    assert_eq!(gain, amount);
    let (amount, loss) = hit(&mut b, None, bubble, (100 << 32) + def, Physical);
    assert_eq!(-loss, amount);

    let atk = 429496729608;
    for (scales, loss) in [
        ([first, second], 464500679073),
        ([second, first], 464500679074),
    ] {
        let (mut b, spot, bubble, def) = with(&scales);
        let expected = (atk, -loss);
        assert_eq!(
            hit(&mut b, Some(spot), bubble, atk + def, Physical),
            expected
        );
    }
}

/// CheckBlocked 32EFBF8 with `_checkBlockedBySource` 0: whoever blocks the target, and an operator that
/// blocks anyone itself (isInCombat 2B7BBE8, 2B5AB7C). A capture has only victims that the attacker blocks
/// (94-p56c battles 1 and 2).
#[test]
fn a_scale_on_the_blocked_counts_for_the_enemies_of_any_blocker() {
    let input = input(&[("char_201_moeshd", 330, (3, 5), 3), (RANG, 340, (4, 5), 2)]);
    let (data, prefabs) = &*DATA;
    let mut b = start(Run::load(data, "main_01-01", prefabs, &input).unwrap());
    let held = |b: &BattleController| {
        let mut enemies = b.enemies();
        enemies.find_map(|(id, _)| b.blocker(id).is_some().then_some(id))
    };
    advance_until(&mut b, |b| {
        b.operators().count() == 2 && b.enemies().count() > 0
    });
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    let nodes = vec![if_blocked(), atk_scale(2.)];
    let passive = passive("blocked", BuffEvent::CalculateDamage, nodes);
    b.put(ids[1], Some(ids[1]), passive);
    let physical = DamageType::Physical;
    let free = b.enemies().next().unwrap().0;
    assert_eq!(b.blocker(free), None);
    assert!(counts_as(&mut b, (ids[1], free), physical, 100));
    advance_until(&mut b, |b| held(b).is_some());
    let enemy = held(&b).unwrap();
    assert_eq!(b.blocker(enemy), Some(ids[0]));
    assert!(counts_as(&mut b, (ids[1], enemy), physical, 200));
    assert!(counts_as(&mut b, (ids[1], ids[0]), physical, 200));
    assert!(counts_as(&mut b, (ids[1], ids[1]), physical, 100));
}

/// The rows for ActionUtil.RunActions 3377290 with nodes whose run shows: a chance too small for
/// any draw but 0 draws and returns false, and a cost and a buff return true.
#[test]
fn a_list_of_nodes_runs_by_the_rules_of_run_actions() {
    let (battle, croissant, rangers) = neighbours();
    let fails = || evade("PHYSICAL_AND_MAGICAL", 1.1e-5);
    let cost = || cost(1);
    let create = || give("MODIFIER_SOURCE", new("new", BuffEvent::TakeDamage, vec![]));
    let run = |nodes: &[Act], source: SourceType| {
        let mut b = battle.clone();
        let from = b.trace().unwrap().len();
        let mut snapshot = Snapshot {
            buff: Some(BuffId {
                target: croissant,
                uid: 0,
            }),
            source: Some(croissant),
            target: Some(croissant),
            modifier: damage(&b, Some(rangers), croissant, DamageType::Physical),
            ..b.snapshot()
        };
        let result = run_as(&mut b, nodes, source, &mut snapshot);
        let rows = b.trace().unwrap()[from..].iter();
        let ran = rows.filter_map(|r| match r.event {
            Event::Draw { .. } => Some("draw"),
            Event::CostMod { .. } => Some("cost"),
            Event::BuffOn { buff: 1.., .. } => Some("buff"),
            _ => None,
        });
        (ran.collect::<Vec<_>>(), result)
    };
    // SourceType.ABILITY, which CreateBuff does not allow. NONE has no bit to refuse (33774C0).
    let (other, none) = (2, 0);
    for (nodes, source, ran, result) in [
        (vec![], BUFF, &[][..], true),
        (vec![if_not(), cost()], BUFF, &[], false),
        (vec![cost()], BUFF, &["cost"], true),
        (vec![fails()], BUFF, &["draw"], false),
        (
            vec![fails(), create(), always_next(), cost()],
            BUFF,
            &["draw"],
            false,
        ),
        (
            vec![fails(), if_not(), cost()],
            BUFF,
            &["draw", "cost"],
            true,
        ),
        (
            vec![fails(), always_next(), cost()],
            BUFF,
            &["draw", "cost"],
            true,
        ),
        (vec![cost(), if_not(), create()], BUFF, &["cost"], false),
        (vec![cost(), create(), cost()], other, &["cost"], false),
        (
            vec![cost(), create(), cost()],
            none,
            &["cost", "buff", "cost"],
            true,
        ),
        (
            vec![cost(), create(), cost()],
            BUFF,
            &["cost", "buff", "cost"],
            true,
        ),
    ] {
        assert_eq!(run(&nodes, source), (ran.to_vec(), result), "{nodes:?}");
    }
}

/// Whether a hit of 100 of the first on the second counts as one of `atk`.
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

/// Each node finds the scale as the one before has left it, and each hit starts with its own.
#[test]
fn the_scales_of_one_hit_multiply_and_do_not_reach_the_next() {
    let (mut b, croissant, rangers) = neighbours();
    let scales = vec![atk_scale(2.), atk_scale(3.)];
    let twice = passive("twice", BuffEvent::CalculateDamage, scales);
    b.put(rangers, None, twice);
    let once = passive("once", BuffEvent::CalculateDamage, vec![atk_scale(5.)]);
    b.put(rangers, None, once);
    let hit = (rangers, croissant);
    for damage in [DamageType::Physical, DamageType::Arts] {
        assert!(counts_as(&mut b, hit, damage, 3000));
    }
    assert!(counts_as(&mut b, hit, DamageType::Heal, 100));
}

/// Croissant evades half of what hits her, by the last of her buffs. One before it can end that one,
/// here with the mode that it lasts with, and then nothing draws for it (27616EC). The end of the walk
/// finishes it (2761588).
#[test]
fn a_buff_that_ends_in_a_walk_does_not_hear_of_its_event() {
    for (mode, draws) in [(0, 1), (1, 0)] {
        let (mut b, croissant, _) = neighbours();
        let switch = New {
            lists: holding(mode),
            grouped: true,
            ..new("mode", BuffEvent::TakeDamage, vec![])
        };
        let switch = vec![give("BUFF_OWNER", switch)];
        let switch = passive("first", BuffEvent::TakeDamage, switch);
        b.put(croissant, None, switch);
        // That of her talent comes again, after it.
        for mode in [1, 0] {
            assert!(b.switch_mode(croissant, mode).unwrap());
        }
        let from = b.trace().unwrap().len();
        struck(
            &mut b,
            Some(croissant),
            croissant,
            Fp::from(1000),
            DamageType::Physical,
        );
        let rows = b.trace().unwrap()[from..].iter();
        let drawn = rows.filter(|r| matches!(r.event, Event::Draw { .. }));
        assert_eq!(drawn.count(), draws);
        assert!(!b.unit(croissant).buffs.has_ended());
    }
}

/// OnCalculateDamage 2764230 finishes the ended buffs after its walk (2764548). So a buff that comes
/// with the end of a mode hears of the next hit only.
#[test]
fn the_ended_buffs_finish_after_the_walk_over_the_buffs_of_the_attacker() {
    let mut input = input(&[("char_201_moeshd", 330, (3, 5), 3)]);
    input.squad[0].phase = 1;
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_01-01", prefabs, &input).unwrap();
    let op = &mut run.squad[0];
    let talent = op
        .talents
        .iter()
        .filter(|t| t.mode == Some(0))
        .find(|t| {
            t.ability
                .is_some_and(|k| !op.combat.abilities[k.0].meta.passive.is_empty())
        })
        .unwrap();
    assert_eq!(&*talent.key, "1");
    let key = talent.ability.unwrap();
    let scale = passive("scale", BuffEvent::CalculateDamage, vec![atk_scale(2.)]);
    let meta = Arc::make_mut(&mut op.combat.abilities[key.0].meta);
    Arc::make_mut(&mut meta.passive)[0] = scale.data;
    op.combat
        .assigned
        .iter_mut()
        .find(|(k, _)| *k == key)
        .unwrap()
        .1
        .board = scale.board;
    let mut b = start(run);
    advance_until(&mut b, |b| b.fixed_frame_cnt() == 700);
    let croissant = b.operators().next().unwrap().0;
    b.put(croissant, None, with(buff("mode", &[]), &holding(1)));
    assert!(b.remove_buff_by_key(croissant, "mode"));
    for expected in [100, 200] {
        let hit = (croissant, croissant);
        assert!(counts_as(&mut b, hit, DamageType::Physical, expected));
    }
}

/// What `atk` of nobody, which kills, does to the buffs and the HP of `id`.
fn lethal(b: &mut BattleController, id: InstanceId) -> Vec<String> {
    changes(b, id, |b| {
        struck(b, None, id, Fp::from(99999), DamageType::Arts);
    })
}

/// The consumer of an attempt is the buff whose node has cancelled it (276BB90-A0). The walk goes on,
/// but a later one finds nothing to consume (3279924), and afterwards it is not the consumer (3279750).
#[test]
fn of_two_buffs_that_can_consume_an_attempt_the_first_does() {
    let (mut b, croissant, _) = neighbours();
    let one = b.put(
        croissant,
        None,
        with(buff("one", &[]), &reborn(1, "next_one")),
    );
    let two = b.put(
        croissant,
        None,
        with(buff("two", &[]), &reborn(1, "next_two")),
    );
    let max = b.unit(croissant).max_hp();
    // So that the hit returns with what it has found, and only the heal changes the HP.
    b.unit_mut(croissant).hp = max;
    for (uid, next) in [(one, "next_one"), (two, "next_two")] {
        assert_eq!(
            lethal(&mut b, croissant),
            [
                format!("hp {}", max.raw_value()),
                format!("on {next}"),
                format!("off {uid}")
            ]
        );
        assert_eq!(b.unit(croissant).hp, max);
    }
    assert_eq!(lethal(&mut b, croissant)[0], "zero");
}

/// HealViaMaxHpRatio returns what ApplyModifier does: false for a heal of nothing (27AA044), and then
/// the nodes after it do not run. HEAL_FREE does not matter to it.
#[test]
fn a_start_goes_on_after_a_heal_of_something_only() {
    for (share, free, rows) in [
        (0., false, &["on next"][..]),
        (1., false, &["on a", "on b", "on next"]),
        (1., true, &["on a", "on b", "on next"]),
    ] {
        let (mut b, croissant, _) = neighbours();
        let max = b.unit(croissant).max_hp();
        b.unit_mut(croissant).hp = max;
        if free {
            b.add_buff(croissant, None, flagged("free", Flag::HealFree))
                .unwrap();
        }
        let start = vec![heal(share), create("a"), create("b")];
        let lists = outliving("next", start);
        let kept = b.put(croissant, None, with(buff("kept", &[]), &lists));
        let mut expected: Vec<_> = rows.iter().map(|&row| row.to_owned()).collect();
        expected.push(format!("off {kept}"));
        // The row of the heal, which is the first thing in the start, or else that of the hit, which returns last.
        let at = if share == 0. { expected.len() } else { 0 };
        let left = if share == 0. { Fp::from(1) } else { max };
        expected.insert(at, format!("hp {}", left.raw_value()));
        assert_eq!(lethal(&mut b, croissant), expected);
    }
}

/// NewBuff lists a buff and gives it its UID and its row before its start, and returns after it (274D608-274D7BC).
#[test]
fn a_buff_comes_after_those_that_its_start_brings_but_is_numbered_before_them() {
    let (mut b, croissant, _) = neighbours();
    let outer = passive(
        "outer",
        BuffEvent::BuffStart,
        vec![create("a"), create("b")],
    );
    let mut first = 0;
    let from = b.trace().unwrap().len();
    let started = started(&mut b, |b| first = b.put(croissant, None, outer));
    let rows = [(first + 1, "a"), (first + 2, "b"), (first, "outer")];
    assert_eq!(started, rows.map(|(uid, key)| (uid, key.to_owned())));
    let rows = b.trace().unwrap()[from..].iter();
    let new = rows.filter_map(|r| match r.event {
        Event::BuffNew { buff, .. } => Some(buff),
        _ => None,
    });
    assert!(new.eq([first, first + 1, first + 2]));
    let uids = uids(&b, croissant);
    assert_eq!(uids[uids.len() - 3..], [first, first + 1, first + 2]);
}

/// The buff that averts the end of its unit creates one that lowers the maximum so far that the HP are
/// gone again. It has not ended by then (FinishBuff comes after), so it consumes this attempt too and
/// creates another, whose maximum changes nothing more. No buff ends twice.
#[test]
fn a_buff_consumes_the_attempt_that_its_own_next_buff_brings() {
    let (mut b, croissant, _) = neighbours();
    let larger = buff("larger", &[(Attribute::MaxHp, Op::Addition, 1e9)]);
    b.add_buff(croissant, None, larger).unwrap();
    let mut next = new("next", BuffEvent::BuffStart, vec![]);
    next.modifiers = vec![(Attribute::MaxHp, Op::FinalScaler, 1e-9)];
    let mut lists = outliving("next", vec![]);
    lists[1].1[1] = give("BUFF_OWNER", next);
    let kept = b.put(croissant, None, with(buff("kept", &[]), &lists));
    b.unit_mut(croissant).hp = Fp::from(1);
    let rows = lethal(&mut b, croissant);
    let expected = ["on next".into(), format!("off {kept}"), "on next".into()];
    assert_eq!(rows, expected);
    assert_eq!(b.unit(croissant).hp, Fp::from(1));
    assert_eq!(lethal(&mut b, croissant)[0], "zero");
}

/// A buff that is still in its start when its unit dies ends with the others, and NewBuff returns none
/// (274D72C-BC).
#[test]
fn a_unit_can_die_in_the_start_of_a_buff() {
    let (mut b, croissant, _) = neighbours();
    let larger = buff("larger", &[(Attribute::MaxHp, Op::Addition, 1e9)]);
    let larger = b.add_buff(croissant, None, larger).unwrap().unwrap().uid;
    b.unit_mut(croissant).hp = Fp::from(1);
    let mut lower = new("lower", BuffEvent::BuffStart, vec![]);
    (lower.modifiers, lower.grouped) = (vec![(Attribute::MaxHp, Op::FinalScaler, 1e-9)], true);
    let start = vec![give("BUFF_OWNER", lower), heal(1.)];
    let outer = passive("outer", BuffEvent::BuffStart, start);
    let mut back = vec![];
    let rows = changes(&mut b, croissant, |b| {
        back = returned(b, |b| _ = b.put(croissant, None, outer));
    });
    let mut expected = vec!["zero".to_owned()];
    expected.extend([1, larger, larger + 1, larger + 2].map(|uid| format!("off {uid}")));
    // The write returns when all this is over, and the NewBuff that brought it after that.
    expected.extend(["hp 0".into(), "on lower".into()]);
    assert_eq!(rows, expected);
    assert_eq!(back, [larger + 2, 0]);
    assert_eq!(b.operators().count(), 1);
}

/// NewBuff asks whether the unit is initialized (274D6F8), which an enemy is until it is recycled: the
/// buff on UID 50 of 95-p56d battle 1 starts (#412737) after its death (#412389).
#[test]
fn a_buff_starts_on_a_dead_enemy_too() {
    let (mut b, _, _) = neighbours();
    advance_until(&mut b, |b| b.enemies().count() > 0);
    let enemy = b.enemies().next().unwrap().0;
    for dead in [false, true] {
        if dead {
            b.finish_me(enemy, Reason::HpZero);
        }
        let outer = passive("outer", BuffEvent::BuffStart, vec![create("a")]);
        let started = started(&mut b, |b| {
            b.put(enemy, None, outer);
        });
        let started: Vec<_> = started.into_iter().map(|(_, key)| key).collect();
        assert_eq!(started, ["a", "outer"], "dead: {dead}");
    }
}

/// OverrideGroup._DoAddInternal 274C900: the refused one has a UID and its row (273F160 comes before), NewBuff
/// returns none, and its finish follows its start (274D7B4).
#[test]
fn a_unique_buff_comes_again_only_after_the_first_has_gone() {
    let (mut b, croissant, rangers) = neighbours();
    let only = |key: &str| {
        let mut only = passive(key, BuffEvent::BuffStart, vec![]);
        only.edit().limits.kind = OverrideType::Unique;
        only
    };
    let give =
        |b: &mut BattleController, id, key: &str| returned(b, |b| _ = b.put(id, None, only(key)));
    let first = give(&mut b, croissant, "only")[0];
    assert_eq!(give(&mut b, croissant, "only"), [0]);
    assert_eq!(give(&mut b, croissant, "other"), [first + 2]);
    assert_eq!(give(&mut b, rangers, "only"), [first + 3]);
    assert_eq!(give(&mut b, croissant, "only"), [0]);
    assert!(b.remove_buff_by_key(croissant, "only"));
    assert!(keyed(&b, croissant, "only").is_empty());
    assert_eq!(give(&mut b, croissant, "only"), [first + 5]);

    let mut refused = passive("only", BuffEvent::BuffFinish, vec![create("finish")]);
    refused.edit().limits.kind = OverrideType::Unique;
    let started = started(&mut b, |b| {
        b.put(croissant, None, refused);
    });
    assert_eq!(buffs(&b)[&(first + 6)].1, "only");
    assert_eq!(started, [(first + 7, "finish".to_owned())]);
    assert_eq!(keyed(&b, croissant, "only"), [first + 5]);
}

/// Each buff is asked at its turn whether it acts (276C038): one that ends itself is through with the
/// event after its own nodes, and the one that takes over its key still hears of it.
#[test]
fn the_next_buff_of_a_key_hears_of_the_event_in_which_the_first_ends() {
    let (mut b, croissant, _) = neighbours();
    let event = BuffEvent::PostTrySetHpZero;
    let first = vec![finish_buff(), cost(1), finish_buff()];
    b.put(croissant, None, passive("one", event, first));
    let second = passive("one", event, vec![cost(2)]);
    let second = b.put(croissant, None, second);
    for expected in [&[1, 2][..], &[2]] {
        let from = b.trace().unwrap().len();
        b.raise(event, croissant, Layer::default());
        let rows = b.trace().unwrap()[from..].iter();
        let changes = rows.filter_map(|r| match r.event {
            Event::CostMod { delta, .. } => Some(delta),
            _ => None,
        });
        assert_eq!(changes.collect::<Vec<_>>(), expected);
        assert_eq!(keyed(&b, croissant, "one"), [second]);
    }
}

/// OnPostTrySetHpZero returns at once if no buff that acts has a node for it (276BEC4, 275C464-78,
/// 273F13C), unlike the others (276B9DC).
#[test]
fn only_the_event_after_an_attempt_leaves_the_ended_buffs_alone_without_a_node() {
    let (base, croissant, _) = neighbours();
    let sweeps = |event, nodes: Option<Vec<Act>>, waits: bool| {
        let mut b = base.clone();
        if waits {
            b.add_buff(croissant, None, buff("hears", &[])).unwrap();
        }
        if let Some(nodes) = nodes {
            b.put(croissant, None, passive("hears", event, nodes));
        }
        let ended = b
            .add_buff(croissant, None, buff("ended", &[]))
            .unwrap()
            .unwrap();
        assert!(b.remove_buff(ended));
        b.raise(event, croissant, Layer::default());
        !b.unit(croissant).buffs.has_ended()
    };
    let some = || Some(vec![always_next()]);
    for (nodes, waits, acts) in [
        (None, false, false),
        (Some(vec![]), false, false),
        (some(), true, false),
        (some(), false, true),
    ] {
        let case = format!("{nodes:?} {waits}");
        assert!(
            sweeps(BuffEvent::BeforeTrySetHpZero, nodes.clone(), waits),
            "{case}"
        );
        assert_eq!(
            sweeps(BuffEvent::PostTrySetHpZero, nodes, waits),
            acts,
            "{case}"
        );
    }
}

/// Modifier.isCancelled holds from the start for an attempt that changes the HP by no more than the
/// tolerance (29CEF64-78). The write leaves 1 HP (27BD5D0-60C, 27BD974), and its consumer is the buff
/// to which the walk comes first (276BB90-A0), whose node finds nothing to consume (3279924). Without a
/// node for the event there is no walk (276B9DC) and so no consumer.
#[test]
fn an_attempt_within_the_tolerance_is_cancelled_whoever_consumes_it() {
    let bystander = || (buff("other", &[]), Raw::new());
    let consumer = || (buff("kept", &[]), reborn(0, "next"));
    // Without the node that consumes, and so without a walk.
    let hears = || {
        let mut lists = reborn(0, "next");
        lists.remove(0);
        (buff("hears", &[]), lists)
    };
    let ended = |uid: u32| vec!["on next".into(), format!("off {uid}")];
    for (buffs, first) in [
        (vec![], false),
        (vec![hears()], false),
        (vec![bystander()], false),
        (vec![bystander(), consumer()], false),
        (vec![consumer(), bystander()], true),
    ] {
        let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(2))], 2);
        let uids: Vec<_> = buffs
            .into_iter()
            .map(|(buff, lists)| b.put(id, None, with(buff, &lists)))
            .collect();
        // Half of them is left, which is dead but 25000 raw away.
        b.unit_mut(id).hp = Fp::from_raw(50000);
        let half = buff("half", &[(Attribute::MaxHp, Op::Addition, -1.)]);
        let mut rows = changes(&mut b, id, |b| {
            b.add_buff(id, None, half).unwrap();
        });
        assert_eq!(rows.pop().unwrap(), "on half");
        // The write returns when all this is over.
        assert_eq!(
            rows.pop().unwrap(),
            format!("hp {}", Fp::from(1).raw_value())
        );
        assert_eq!(rows, if first { ended(uids[0]) } else { vec![] });
        assert_eq!(b.unit(id).hp, Fp::from(1));
    }
}

/// Buff._RunActions counts for each buff and event how deep its nodes run within themselves, and stops
/// at the limit of the event (2741C84-D94, 274B2E8).
#[test]
fn each_buff_has_its_own_depth_for_each_event() {
    use BuffEvent::{PostTrySetHpZero, TakeDamage, TargetKilled};
    let (mut b, croissant, _) = neighbours();
    let lists = [TakeDamage, PostTrySetHpZero, TargetKilled];
    let lists = lists.map(|event| (event, vec![always_next()]));
    let one = b.put(croissant, None, with(buff("one", &[]), &lists));
    let two = b.put(croissant, None, with(buff("two", &[]), &lists));
    let buffs = &mut b.unit_mut(croissant).buffs;
    for (event, depth) in [(TakeDamage, 2), (PostTrySetHpZero, 2), (TargetKilled, 10)] {
        for _ in 0..depth {
            assert!(buffs.enter(one, event).is_some(), "{event:?}");
        }
        assert!(buffs.enter(one, event).is_none(), "{event:?}");
        assert!(buffs.enter(two, event).is_some(), "{event:?}");
    }
    buffs.leave(one);
    assert!(buffs.enter(one, PostTrySetHpZero).is_none());
    assert!(buffs.enter(one, TargetKilled).is_some());
}

/// The second heal of each next buff wraps, so each brings another attempt within the nodes of the one
/// that has averted the last. That one consumes the third as well, but does not hear of it any more.
#[test]
fn a_buff_hears_only_twice_of_attempts_within_its_own_nodes() {
    let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(1_500_000_000))], 1);
    let lists = outliving("next", vec![heal(1.), heal(1.)]);
    let kept = b.put(id, None, with(buff("kept", &[]), &lists));
    let rows = lethal(&mut b, id);
    // Each write that changes them has its row at its return: the first heal of either buff, the second
    // one of the inner and then of the outer one. The hit leaves the 1 that it has found.
    let hp = |hp: i32| format!("hp {}", Fp::from(hp).raw_value());
    assert_eq!(
        rows,
        [
            hp(1_500_000_000),
            hp(1_500_000_000),
            hp(1),
            "on next".into(),
            format!("off {kept}"),
            hp(1),
            "on next".into()
        ]
    );
    assert_eq!(b.unit(id).hp, Fp::from(1));
}

/// Modifier.get_finalDelta 29D0010: a heal that wraps below zero is one of nothing. It still counts as
/// a heal, so the nodes after it run.
#[test]
fn a_heal_that_wraps_changes_nothing() {
    let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(1_500_000_000))], 7);
    let outer = passive("outer", BuffEvent::BuffStart, vec![heal(2.), create("a")]);
    let rows = changes(&mut b, id, |b| {
        b.put(id, None, outer);
    });
    assert_eq!(rows, ["on a", "on outer"]);
    assert_eq!(b.unit(id).hp, Fp::from(7));
}
