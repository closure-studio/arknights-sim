//! The lifetime of a projectile, in battles on a copy of the record of the arrow.
use crate::common::{ID, MIRROR, PREFABS, SABER, SLIME};
use crate::skills::component;
use crate::slots::{Deploy, RANG, arena, fight, input};
use crate::unit_modes::{edited, field, record};
use arknights_sim::stage::{PrefabData, Run};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};

const ARROW: &str = "projectile_arrow";
const PROJECTILE: &str = "Torappu.Battle.SimpleProjectile";
const MOVEMENT: &str = "Torappu.Battle.Projectiles.ParacurveMovement";
/// FIXED_DELTA_TIME_FP. An f32 holds the first multiples of it exactly.
const TICK: i64 = 143_165_440;
const METEOR: u32 = 3;
/// The arrow of the Ranger flies from F49 to F54, in 5 steps, and that of Meteor from F51 to F58.
const SQUAD: [Deploy<'static>; 2] = [(RANG, 1, (2, 1), 2), ("char_126_shotst", 2, (2, 2), 2)];
const LAUNCH: u32 = 51;
const STEPS: u32 = 7;

fn battle(prefabs: &PrefabData, hp: i32) -> Vec<Record> {
    let (_root, data) = arena(SLIME, |enemy| {
        enemy["attributes"]["maxHp"]["m_value"] = json!(hp);
    });
    fight(&data, prefabs, &SQUAD, 70)
}

/// The battle with arrows that live for `steps` steps.
fn limited(steps: u32, hp: i32) -> Vec<Record> {
    let seconds = (i64::from(steps) * TICK) as f32 / (1i64 << 32) as f32;
    let mut arrow = record("projectile", ARROW);
    let projectile = component(&mut arrow, PROJECTILE);
    *field(projectile, "_lifeTime") = json!(format!("{:08x}", seconds.to_bits()));
    let (_root, prefabs) = edited(&[SLIME], "projectile", ARROW, &arrow);
    battle(&prefabs, hp)
}

/// The arrow of Meteor, and its rows and the hits in the frame in which it ends.
fn end(records: &[Record]) -> (u32, Vec<Event>) {
    let launch = |r: &Record| match r.event {
        Event::Launch { uid, source, .. } if source == METEOR => Some((r.frame, uid)),
        _ => None,
    };
    let (frame, shot) = records.iter().find_map(launch).unwrap();
    assert_eq!(frame, LAUNCH);
    let ends = |r: &&Record| matches!(r.event, Event::FlyEnd { uid, .. } if uid == shot);
    let last = records.iter().find(ends).unwrap().frame;
    let own = |e: &Event| match *e {
        Event::ProjReached { uid }
        | Event::ProjStop { uid }
        | Event::ProjRecycle { uid }
        | Event::Impact { uid, .. }
        | Event::FlyEnd { uid, .. } => uid == shot,
        Event::Damage { .. } => true,
        _ => false,
    };
    let rows = records.iter().filter(|r| r.frame == last);
    let rows = rows.map(|r| r.event.clone()).filter(own);
    (shot, rows.collect())
}

fn fly_end(uid: u32, steps: u32) -> Event {
    let time = i64::from(steps) * TICK;
    Event::FlyEnd { uid, time }
}

#[test]
fn a_projectile_whose_time_is_over_hits_from_where_it_is() {
    const HP: i32 = 100_000;
    let whole = battle(&PREFABS, HP);
    let (uid, arrival) = end(&whole);
    let [reached, hit, stop, recycle, impact, last] = &arrival[..] else {
        panic!("{arrival:?}");
    };
    assert!(matches!(hit, Event::Damage { source: METEOR, .. }));
    let found = [reached, stop, recycle, last].map(Event::clone);
    let own = [
        Event::ProjReached { uid },
        Event::ProjStop { uid },
        Event::ProjRecycle { uid },
        fly_end(uid, STEPS),
    ];
    assert_eq!(found, own);
    // It arrives one step before its end.
    assert_eq!(limited(STEPS + 1, HP), whole);
    // It would arrive in the step of its end, or later. The order of the rows but for `reached`, for
    // which that projectile lacks a movement: 40-p51-a battle 4, seq 782992-783009.
    for steps in [STEPS, STEPS - 1] {
        let records = limited(steps, HP);
        let expected = [stop, hit, stop, impact, reached, recycle].map(Event::clone);
        let (_, rows) = end(&records);
        assert_eq!(rows[..6], expected, "{steps}");
        assert_eq!(rows[6..], [fly_end(uid, steps)]);
        let hits = |r: &&Record| r.event == *hit;
        let frame = records.iter().find(hits).unwrap().frame;
        assert_eq!(frame, LAUNCH + steps);
    }
}

#[test]
fn a_projectile_whose_time_is_over_after_its_target_died_hits_nobody() {
    let records = limited(STEPS - 1, 1);
    let died = |r: &&Record| matches!(r.event, Event::Damage { after: 0, .. });
    assert_eq!(records.iter().find(died).unwrap().frame, 54);
    let (uid, rows) = end(&records);
    let expected = [
        Event::ProjStop { uid },
        Event::ProjReached { uid },
        Event::ProjRecycle { uid },
        fly_end(uid, STEPS - 1),
    ];
    assert_eq!(rows, expected);
}

#[test]
fn a_projectile_that_ends_in_another_way_is_refused_by_its_field() {
    let bits = |v: f32| json!(format!("{:08x}", v.to_bits()));
    let cases: [(&str, &str, Value); 9] = [
        (PROJECTILE, "_lifeTimeType", json!(2)),
        (PROJECTILE, "_getLifeTimeFromBB", json!(1)),
        (PROJECTILE, "_lifeTime", bits(-1.)),
        (PROJECTILE, "_lifeTime", bits(f32::NAN)),
        (PROJECTILE, "_lifeTime", bits(2147483648.)),
        (PROJECTILE, "_stopWhenSourceInvalid", json!(1)),
        (PROJECTILE, "_alwaysHitTraceTargetInTheEnd", json!(0)),
        (PROJECTILE, "_alwaysReachInTheEnd", json!(1)),
        (MOVEMENT, "_forceReachedWhenTimeup", json!(0)),
    ];
    for (class, name, value) in cases {
        let mut arrow = record("projectile", ARROW);
        *field(component(&mut arrow, class), name) = value;
        let (_root, prefabs) = edited(&[SLIME, SABER], "projectile", ARROW, &arrow);
        let squad = input(&[(RANG, 160, (4, 3), 1)]);
        let error = Run::load(&MIRROR, ID, &prefabs, &squad).err().unwrap();
        let expected = format!("{RANG}.{name}: require");
        assert!(error.to_string().contains(&expected), "{expected}\n{error}");
    }
}
