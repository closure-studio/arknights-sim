//! HP recovery and the limits of attributes, on edited data through the production loader.
use crate::common::{CHARS, ID, PREFABS, Root, SLIME, replay, shipped};
use crate::slots::{BAIT, Deploy, RANG, SPOT, arena, input};
use crate::stun::{BLOCKER, ENEMY, Stun, find};
use crate::unit_modes::squad_cut;
use arknights_sim::engine::{BattleController, Phase};
use arknights_sim::stage::{GameData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::sync::Arc;

const ONE: i64 = 1 << 32;
/// The first tick of the enemy, which spawns in P7 of F1.
const FIRST: u32 = 2;

fn begin(data: &GameData, squad: &[Deploy<'_>]) -> BattleController {
    let run = Run::load(data, ID, &PREFABS, &input(squad)).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

fn set(values: Value) -> impl Fn(&mut Value) {
    move |enemy| {
        for (name, value) in values.as_object().unwrap() {
            enemy["attributes"][name] = json!({ "m_defined": true, "m_value": value });
        }
    }
}

/// Expiries in `ticks` updates of a PrecisePeriodicTimer that waits its first period: the wait goes
/// on by P while less than 42950 raw is left (3E6F2D4, 3E6F1D8, 3E6F36C).
fn points(period: i64, ticks: u32) -> i64 {
    if period == 0 {
        return 0;
    }
    (i64::from(ticks) * 143_165_440 + 42_949) / period
}

/// Every write of the HP of the enemy: in its update by the timer alone, a row for each point, and else a wound.
/// Returns in how many updates it recovers.
#[track_caller]
fn check_recovery(b: &BattleController, period: i64, max: i64) -> usize {
    let mut hp = max;
    let mut rows = 0;
    let writes = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::Hp {
            uid: ENEMY,
            before,
            after,
        } => Some((r.frame, r.phase, before, after)),
        _ => None,
    });
    let mut writes = writes.peekable();
    for frame in FIRST..=b.fixed_frame_cnt() {
        while let Some((_, _, before, after)) = writes.next_if(|w| w.0 < frame) {
            assert!(before == hp && after < before, "F{}", frame - 1);
            hp = after;
        }
        let tick = frame - FIRST + 1;
        let gain = (points(period, tick) - points(period, tick - 1)) * ONE;
        let after = (hp + gain).min(max);
        let update = (frame, Some(Phase::ObjectFixedUpdate));
        let mut actual = Vec::new();
        while let Some((_, _, before, after)) = writes.next_if(|w| (w.0, w.1) == update) {
            actual.push((before, after));
        }
        let mut expected = Vec::new();
        while hp != 0 && hp < after {
            expected.push((hp, (hp + ONE).min(max)));
            hp = expected.last().unwrap().1;
        }
        assert_eq!(actual, expected, "F{frame}");
        rows += usize::from(!expected.is_empty());
    }
    rows
}

#[test]
fn a_hurt_enemy_recovers_by_the_native_timer_also_when_stunned() {
    // The rate and the raw period FP.One / rate (99EE078).
    for (rate, period, rows) in [
        (-5., 0, 0),
        (0., 0, 0),
        (1., 4_294_967_296, 8),
        (80., 53_687_091, 200),
        (150., 28_633_115, 200),
        // Full again after a few ticks each time.
        (2000., 2_147_484, 20),
    ] {
        let (_root, data) = arena(SLIME, set(json!({ "hpRecoveryPerSec": rate })));
        let mut b = begin(&data, &[BLOCKER]);
        replay::advance_to(&mut b, 120);
        b.stun(find(&b, ENEMY));
        replay::advance_to(&mut b, 200);
        b.end_stun(find(&b, ENEMY));
        replay::advance_to(&mut b, 300);
        let found = check_recovery(&b, period, 100_000 * ONE);
        assert!(
            found >= rows && (rows > 0 || found == 0),
            "rate {rate}: {found}"
        );
    }
}

#[test]
fn an_enemy_recovers_in_the_tick_of_its_exit_but_not_after_its_end() {
    // The words of the enemy from the frame of its end on, until the frame after.
    let end = |max: i32, squad: &[Deploy<'_>]| {
        let recovering = json!({ "hpRecoveryPerSec": 80, "maxHp": max });
        let (_root, data) = arena(SLIME, set(recovering));
        let mut b = begin(&data, squad);
        replay::advance_to(&mut b, FIRST);
        while b.enemies().any(|(_, e)| e.state().is_some()) {
            b.on_tick(|_, _| {});
        }
        let frame = b.fixed_frame_cnt();
        b.on_tick(|_, _| {});
        let word = |e: &Event| match e {
            Event::Hp {
                uid: ENEMY,
                before,
                after,
            } if after > before => Some("recover"),
            Event::Log {
                log_type: 3,
                source,
                extra,
                ..
            } if source.uid == ENEMY => Some(if extra == "1" { "finish" } else { "death" }),
            Event::UnitEnd { uid: ENEMY, .. } => Some("end"),
            _ => None,
        };
        let since = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
        let words = since.filter_map(|r| {
            let phase = r.phase.map_or(0, |phase| phase as u8 + 1);
            Some((r.frame - frame, phase, word(&r.event)?))
        });
        let mut words: Vec<_> = words.collect();
        // Several points a tick.
        words.dedup_by(|next, last| next == last && next.2 == "recover");
        words
    };
    // Beside the last tiles of the route.
    let shooter = (RANG, 1, (2, 8), 0);
    let exit = [
        (0, 3, "recover"),
        (0, 3, "finish"),
        (0, 0, "end"),
        (1, 0, "end"),
    ];
    assert_eq!(end(100_000, &[shooter]), exit);
    // The strike of P7 comes after its update.
    let death = [
        (0, 3, "recover"),
        (0, 7, "death"),
        (0, 0, "end"),
        (1, 0, "end"),
    ];
    assert_eq!(end(1000, &[BLOCKER]), death);
}

#[test]
fn attributes_keep_to_their_native_limits() {
    let wild = json!({
        "maxHp": 0, "atk": -1, "def": -100, "magicResistance": 150.0, "moveSpeed": 0.05,
        "attackSpeed": 5.0, "baseAttackTime": 1.0, "tauntLevel": 7, "hpRecoveryPerSec": -3.0,
        "epResistance": -4.0
    });
    let (_root, data) = arena(SLIME, set(wild));
    let mut b = begin(&data, &[BLOCKER]);
    replay::advance_to(&mut b, 60);
    let mut panels = b.trace().unwrap().iter().filter_map(|r| match &r.event {
        Event::Panel {
            uid: ENEMY,
            hp,
            slots,
        } => Some((*hp, slots.0)),
        _ => None,
    });
    let (hp, slots) = panels.next().unwrap();
    assert_eq!(hp, ONE);
    // FP(0.1f) is 429496736 raw.
    let expected = [
        (0, ONE),
        (1, 0),
        (2, 0),
        (3, 100 * ONE),
        (6, 429_496_736),
        (7, 20 * ONE),
        (8, ONE),
        (13, 0),
        (20, 2 * ONE),
        (32, 0),
    ];
    for (slot, raw) in expected {
        assert_eq!(slots[slot], raw, "slot {slot}");
    }
}

#[test]
fn the_limits_reach_the_interval_the_speed_and_the_damage() {
    let run = |values: Value, squad: &[Deploy<'_>]| {
        let (_root, data) = arena(SLIME, set(values));
        let mut b = begin(&data, squad);
        replay::advance_to(&mut b, 200);
        b.trace().unwrap().to_vec()
    };
    // 1 s at 20 and at 600; the panel keeps 1000.
    for (speed, period) in [(5., 21_474_836_485), (1000., 715_827_883)] {
        let records = run(
            json!({ "attackSpeed": speed, "baseAttackTime": 1.0 }),
            &[BLOCKER],
        );
        let cast = records.iter().find_map(|r| match r.event {
            Event::Cast {
                uid: ENEMY,
                cooldown,
                ..
            } => Some(cooldown),
            _ => None,
        });
        assert_eq!(cast, Some(period), "attack speed {speed}");
    }
    let way = |speed: f32| {
        let records = run(json!({ "moveSpeed": speed }), &[BAIT]);
        let steps = records.into_iter().filter_map(|r| match r.event {
            Event::UnitEnd {
                uid: ENEMY,
                position,
                velocity,
                ..
            } => Some((position, velocity)),
            _ => None,
        });
        steps.collect::<Vec<_>>()
    };
    assert_eq!(way(0.05), way(0.1));
    let hit = |def: i32| {
        let records = run(json!({ "def": def }), &[BLOCKER]);
        let hit = records.iter().find_map(|r| match r.event {
            Event::Modify {
                uid: ENEMY,
                target_type: 0,
                amount,
                ..
            } => Some(amount),
            _ => None,
        });
        hit.unwrap()
    };
    assert_eq!(hit(-100), hit(0));
}

#[test]
fn an_operator_hit_rate_is_read_from_its_own_panel_slot() {
    for (name, index) in [("damageHitratePhysical", 33), ("damageHitrateMagical", 34)] {
        let mut cut = squad_cut();
        cut[CHARS][SPOT] = shipped(CHARS, SPOT);
        let frames = &mut cut[CHARS][SPOT]["phases"][0]["attributesKeyFrames"];
        for frame in frames.as_array_mut().unwrap() {
            frame["data"][name] = json!(0.5);
        }
        let root = Root::write(&cut);
        let data = root.data();
        let mut b = begin(&data, &[(SPOT, 30, (2, 2), 1)]);
        replay::advance_to(&mut b, 40);
        let slots = b
            .trace()
            .unwrap()
            .iter()
            .find_map(|r| match &r.event {
                Event::Panel {
                    // Two previews plus the two references of main_00-01 (2A2DCA0).
                    uid: 5,
                    slots,
                    ..
                } => Some(&slots.0),
                _ => None,
            })
            .unwrap();
        assert_eq!(slots[index], ONE / 2, "{name}");
    }
}

/// Each is within the range of FP and their sum is not, where a point of recovery would wrap.
#[test]
fn an_operator_whose_hp_leave_the_range_of_fp_is_refused() {
    for (trust, accepted) in [(0, true), (128, false)] {
        let mut cut = squad_cut();
        cut[CHARS][SPOT] = shipped(CHARS, SPOT);
        let row = &mut cut[CHARS][SPOT];
        for frame in row["phases"][0]["attributesKeyFrames"]
            .as_array_mut()
            .unwrap()
        {
            frame["data"]["maxHp"] = json!(2147483520);
        }
        for frame in row["favorKeyFrames"].as_array_mut().unwrap() {
            frame["data"]["maxHp"] = json!(trust);
        }
        let root = Root::write(&cut);
        let data = root.data();
        let error = Run::load(&data, ID, &PREFABS, &input(&[(SPOT, 30, (2, 2), 1)])).err();
        let error = error.map(|e| e.to_string()).unwrap_or_default();
        assert_eq!(error.is_empty(), accepted, "{error}");
        assert!(
            accepted || error.contains("squad[1].maxHp: require"),
            "{error}"
        );
    }
}

#[test]
fn a_full_enemy_saves_no_expiry_for_its_first_wound() {
    let (_root, data) = arena(SLIME, set(json!({ "hpRecoveryPerSec": 1.0 })));
    let mut b = begin(&data, &[BLOCKER]);
    replay::advance_to(&mut b, 200);
    let records = b.trace().unwrap();
    let hurt = records.iter().find(|r| {
        matches!(
            r.event,
            Event::Modify {
                uid: ENEMY,
                target_type: 0,
                real: ..0,
                ..
            }
        )
    });
    let hurt = hurt.unwrap().frame;
    let first = records
        .iter()
        .find_map(|r| match r.event {
            Event::Hp {
                uid: ENEMY,
                before,
                after,
            } if after > before => Some((r.frame, after - before)),
            _ => None,
        })
        .unwrap();
    // Expiries come at ticks 30, 60, 90...
    let due = (hurt + 1..).find(|f| (f - FIRST + 1) % 30 == 0).unwrap();
    assert!(hurt > FIRST + 30, "hurt at F{hurt}");
    assert_eq!(first, (due, ONE));
}
