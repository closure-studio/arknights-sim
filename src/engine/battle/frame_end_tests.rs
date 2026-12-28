//! The rows at the end of a frame.
use super::side_tests::advance_until;
use super::talent_tests::{neighbours, uids};
use super::*;
use crate::engine::scheduler::MAIN;
use crate::trace::Event;

/// Every unit of ObjectManager in its order, with what it blocks behind it.
#[test]
fn a_frame_ends_with_the_units_and_then_the_battle() {
    let (mut b, croissant, _) = neighbours();
    advance_until(&mut b, |b| !b.unit(croissant).block.list.is_empty());
    let from = b.trace().unwrap().len();
    b.on_tick(|_, _| {});
    let own = b.instance_uid(croissant);
    let blocked = b.instance_uid(b.unit(croissant).block.list[0].enemy);
    let rows = &b.trace().unwrap()[from..];
    let first = rows
        .iter()
        .position(|r| matches!(r.event, Event::UnitEnd { .. }));
    let rows = &rows[first.unwrap()..];
    assert!(rows.iter().all(|r| r.phase.is_none()));
    let mut expected = Vec::new();
    for &id in b.tables().all() {
        let uid = b.instance_uid(id);
        expected.push(("unit_end", uid));
        if id == croissant {
            expected.push(("block_end", uid));
        }
    }
    expected.push(("snap", 0));
    let words = rows.iter().filter_map(|r| match r.event {
        Event::UnitEnd { uid, .. } => Some(("unit_end", uid)),
        Event::BlockEnd { uid, .. } => Some(("block_end", uid)),
        Event::Snap { .. } => Some(("snap", 0)),
        _ => None,
    });
    assert_eq!(words.collect::<Vec<_>>(), expected);
    let block = Event::BlockEnd {
        uid: own,
        volume: 1,
        enemies: vec![blocked],
    };
    assert!(rows.iter().any(|r| r.event == block));
    let end = |own: u32| {
        rows.iter().find_map(|r| match r.event {
            Event::UnitEnd {
                uid,
                hp,
                buffs,
                state,
                cursor,
                ..
            } if uid == own => Some((hp, buffs as usize, state, cursor)),
            _ => None,
        })
    };
    let unit = b.unit(croissant);
    let state = unit.machine.current();
    let buffs = uids(&b, croissant).len();
    // An operator has no route.
    assert_eq!(end(own), Some((unit.hp.raw_value(), buffs, state, -1)));
    assert!(end(blocked).unwrap().3 >= 0);
}

/// The recorder writes 0 for an object that is in its pool and -1 without a cursor.
#[test]
fn a_frame_ends_with_a_number_for_what_is_not_there() {
    let (mut b, croissant, _) = neighbours();
    advance_until(&mut b, |b| !b.unit(croissant).block.list.is_empty());
    let own = &mut b.unit_mut(croissant).block.list[0];
    own.object = u32::MAX;
    let enemy = own.enemy;
    b.enemy_mut(enemy).cursors = Default::default();
    let from = b.trace().unwrap().len();
    b.record_frame_end();
    let (of, rows) = (b.instance_uid(enemy), &b.trace().unwrap()[from..]);
    let has = |own: &dyn Fn(&Event) -> bool| rows.iter().any(|r| own(&r.event));
    assert!(has(
        &|e| matches!(e, Event::BlockEnd { enemies, .. } if *enemies == [0])
    ));
    assert!(has(
        &|e| matches!(*e, Event::UnitEnd { uid, cursor: -1, .. } if uid == of)
    ));
}

/// PopulateSnapshotToHashBuilder: each number has its place.
#[test]
fn the_last_row_of_a_frame_counts_the_battle() {
    let (mut b, ..) = neighbours();
    let player = b.running_game().player_mut(PlayerSide::Default);
    (player.life_point, player.cost, player.limit) = (11, 12, 13);
    let enemy = b.enemies().next().unwrap().0;
    let sc = b.scheduler_mut(MAIN);
    (sc.wave_enemies, sc.final_enemies) = (vec![enemy], vec![enemy; 2]);
    (sc.blocking, sc.serial, sc.completed_waves) = (3, 4, 5);
    let counts = &mut sc.counts;
    (counts.finished, counts.killed, counts.missed) = (6, 7, 8);
    b.record_frame_end();
    let expected = Event::Snap {
        hash: (),
        life: 11,
        cost: 12,
        limit: 13,
        finished: 6,
        killed: 7,
        rest: [1, 2, 3, 4, 5, 8],
    };
    assert_eq!(b.trace().unwrap().last().unwrap().event, expected);
}
