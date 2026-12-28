//! The heal-free, block-free and invincible flags and `stunImmune` in fights, on edited data
//! through the production loader. Heals are in `src/engine/battle/heal_tests.rs`.
use crate::buffs::adding;
use crate::common::{CHARS, CUT, ID, LEVEL, PREFABS, SLIME, replay, shipped};
use crate::slots::{BAIT, Deploy, NCBOW, SPOT, arena, input, stage};
use crate::stun::{BLOCKER, ENEMY, OPERATOR, assert_log, find, stunning};
use arknights_sim::engine::{Attribute, BattleController, Buff, Flag, Fp};
use arknights_sim::stage::{GameData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::fs;
use std::sync::Arc;

fn begin(data: &GameData, squad: &[Deploy<'_>]) -> BattleController {
    let run = Run::load(data, ID, &PREFABS, &input(squad)).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// Gives `uid` the flag after tick `on`.
fn give(b: &mut BattleController, uid: u32, on: u32, flag: Flag) {
    replay::advance_to(b, on);
    let buff = Buff {
        flags: vec![flag],
        ..stunning("flag", None)
    };
    b.add_buff(find(b, uid), None, buff).unwrap();
}

fn take(b: &mut BattleController, uid: u32, off: u32) {
    replay::advance_to(b, off);
    assert!(b.remove_buff_by_key(find(b, uid), "flag"));
}

/// The rows from tick `from` on, without the flag, also in the number of buffs, and the search periods.
fn rows(b: &BattleController, from: u32) -> Vec<(u32, Event)> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= from);
    let kept = records.filter(|r| {
        !matches!(
            r.event,
            Event::BuffNew { .. }
                | Event::BuffOn { .. }
                | Event::BuffOff { .. }
                | Event::Search { .. }
        )
    });
    let mut kept: Vec<_> = kept.map(|r| (r.frame, r.event.clone())).collect();
    for (_, event) in &mut kept {
        if let Event::UnitEnd { buffs, .. } = event {
            *buffs = 0;
        }
    }
    kept
}

#[test]
fn damage_on_an_invincible_unit_is_cancelled_and_leaves_the_fight_as_it_is() {
    // The strike of F105 and the arrow launched at F123, not yet begun or on their way when the flag
    // comes. With the ATK that comes at the same time each would kill.
    let (_root, data) = arena(NCBOW, |_| {});
    for (squad, on, hit) in [(BLOCKER, 80, 105), (BLOCKER, 104, 105), (BAIT, 123, 126)] {
        let play = |flagged: bool| {
            let mut b = begin(&data, &[squad]);
            replay::advance_to(&mut b, on);
            let enemy = find(&b, ENEMY);
            let strong = adding("atk", Attribute::Atk, 100_000.);
            b.add_buff(enemy, None, strong).unwrap();
            if flagged {
                give(&mut b, OPERATOR, on, Flag::Invincible);
            }
            replay::advance_to(&mut b, hit);
            b
        };
        let hits = |b: &BattleController| {
            let rows = rows(b, hit).into_iter();
            let mut written = 0;
            let mut word = |e| match e {
                Event::ProjReached { .. } => Some("reached".into()),
                Event::Hp { before, after, .. } => {
                    written = after - before;
                    None
                }
                Event::Modify {
                    uid,
                    source: ENEMY,
                    target_type: 0,
                    amount,
                    real,
                    applied,
                    reason,
                    ..
                } => {
                    assert_eq!(real, std::mem::take(&mut written));
                    Some(format!("damage {uid} {amount} {applied} {reason}"))
                }
                Event::HpZero { .. } => Some("zero".into()),
                Event::ProjRecycle { .. } => Some("recycle".into()),
                Event::Impact { result, .. } => Some(format!("impact {result}")),
                Event::ProjStop { .. } => Some("stop".into()),
                _ => None,
            };
            rows.filter_map(|(_, e)| word(e)).collect::<Vec<String>>()
        };
        let lethal = hits(&play(false));
        // HP reach zero inside the settlement, before its row.
        let at = lethal.iter().position(|w| w == "zero").unwrap();
        let settled = lethal[at + 1].strip_suffix(" 1 0").unwrap();
        assert!(settled.starts_with(&format!("damage {OPERATOR} ")));
        assert!(!lethal.iter().any(|w| w.contains(" 0 ")));
        let refused = format!("{settled} 0 1");
        let mut expected = lethal.clone();
        expected.splice(at..at + 2, [refused]);
        let b = play(true);
        assert_eq!(hits(&b), expected, "{on}");
        assert_eq!(b.operators().count(), 1);
    }
}

#[test]
fn whoever_holds_or_shoots_an_invincible_unit_finds_no_target() {
    let (_root, data) = arena(NCBOW, |_| {});
    // The enemy shoots at F33, F106 and F179. Found invincible at F106, the operator is shot by the
    // first search that finds it without.
    let mut b = begin(&data, &[BAIT]);
    give(&mut b, OPERATOR, 100, Flag::Invincible);
    replay::advance_to(&mut b, 179);
    assert_log(&b, ENEMY, 101, &[]);
    take(&mut b, OPERATOR, 180);
    replay::advance_to(&mut b, 182);
    assert_log(&b, ENEMY, 101, &[(181, "cast"), (181, "1>2")]);

    // Blocked, both strike from F89 and F90 on. The enemy goes on, its blocker does not start again,
    // but the cast under way hits and is cancelled.
    let play = |flag| {
        let mut b = begin(&data, &[BLOCKER]);
        give(&mut b, ENEMY, 95, flag);
        replay::advance_to(&mut b, 170);
        b
    };
    let (b, control) = (play(Flag::Invincible), play(Flag::HealFree));
    let casts = |b: &BattleController, unit| {
        let casts = rows(b, 90).into_iter();
        let casts = casts.filter(|(_, e)| matches!(e, Event::Cast { uid, .. } if *uid == unit));
        casts.map(|(frame, _)| frame).collect::<Vec<_>>()
    };
    assert_eq!(casts(&control, OPERATOR), [90, 127, 164]);
    assert_eq!(casts(&b, OPERATOR), [90]);
    assert_eq!(casts(&b, ENEMY), casts(&control, ENEMY));
    let reasons = |b: &BattleController| {
        let rows = rows(b, 90).into_iter();
        let rows = rows.filter_map(|(frame, e)| match e {
            Event::Modify {
                uid,
                applied: 0,
                reason,
                ..
            } => Some((frame, uid, reason)),
            _ => None,
        });
        rows.collect::<Vec<_>>()
    };
    assert_eq!(reasons(&b), [(107, ENEMY, 1)]);
    assert!(reasons(&control).is_empty());
}

#[test]
fn a_block_free_enemy_leaves_its_blocker_and_passes_the_next() {
    let (_root, data) = arena(NCBOW, |_| {});
    // Its cast of F89 ends as ever. Then it walks, and shoots like any enemy in MOVE.
    let mut b = begin(&data, &[BLOCKER]);
    give(&mut b, ENEMY, 99, Flag::BlockFree);
    replay::advance_to(&mut b, 125);
    let hit = [(100, "free"), (104, "event"), (105, "damage")];
    let walk = [(119, "end 0"), (120, "3>1"), (121, "cast"), (121, "1>2")];
    assert_log(&b, ENEMY, 100, &[&hit[..], &walk].concat());
    // Once blockable again within reach, it is held by the next search.
    take(&mut b, ENEMY, 125);
    replay::advance_to(&mut b, 128);
    let log = rows(&b, 126).into_iter();
    let blocks = log.filter(|(_, e)| matches!(e, Event::Block { enemy: ENEMY, .. }));
    assert_eq!(blocks.count(), 1);

    // With the flag from the start it walks as if no one stood there.
    let (_root, data) = arena(SLIME, |_| {});
    let walk = |squad: &[Deploy<'_>], flag| {
        let mut b = begin(&data, squad);
        replay::advance_to(&mut b, 5);
        let (id, _) = b.enemies().next().unwrap();
        let uid = b.instance_uid(id);
        give(&mut b, uid, 5, flag);
        let held = |e: &Event| matches!(e, Event::Block { .. });
        let positions = (6..=200).map(|frame| {
            replay::advance_to(&mut b, frame);
            b.enemies().next().unwrap().1.map_position()
        });
        let positions: Vec<_> = positions.collect();
        let blocks = b.trace().unwrap().iter().filter(|r| held(&r.event));
        (positions, blocks.count())
    };
    let alone = walk(&[], Flag::HealFree);
    assert_eq!(walk(&[BLOCKER], Flag::BlockFree), alone);
    assert_eq!(walk(&[BLOCKER], Flag::HealFree).1, 1);
}

#[test]
fn a_release_by_the_flag_stops_the_move_to_the_block_position() {
    // Blocked at F69 near the centre of the tile, it is moved for 0.2 s, in P1 of each tick, before
    // its own update releases it (2B8D5E4, 2B89CD4-D1C).
    let (_root, data) = arena(SLIME, |_| {});
    let play = |flag| {
        let mut b = begin(&data, &[(SPOT, 68, (1, 1), 1)]);
        replay::advance_to(&mut b, 70);
        let (id, _) = b.enemies().next().unwrap();
        let uid = b.instance_uid(id);
        give(&mut b, uid, 70, flag);
        let position = |b: &BattleController| b.enemies().next().unwrap().1.map_position();
        let positions = (71..=75).map(|frame| {
            replay::advance_to(&mut b, frame);
            position(&b)
        });
        positions.collect::<Vec<_>>()
    };
    let (free, held) = (play(Flag::BlockFree), play(Flag::HealFree));
    assert_eq!(free[0], held[0]);
    assert!(held.windows(2).all(|w| w[0] != w[1]));
    assert_eq!(free[1..], [free[0]; 4]);
}

#[test]
fn a_block_free_operator_holds_no_one_and_fights_on() {
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[BLOCKER]);
    give(&mut b, OPERATOR, 99, Flag::BlockFree);
    take(&mut b, OPERATOR, 109);
    replay::advance_to(&mut b, 126);
    // As in `a_stunned_operator_releases_all_and_blocks_none_until_it_is_back`, but its cast runs on.
    let expected = [
        (90, "cast"),
        (90, "1>2"),
        (100, "free all"),
        (106, "event"),
        (107, "damage"),
        (110, "block"),
        (123, "end 0"),
    ];
    assert_log(&b, OPERATOR, 90, &expected);
}

fn defined(value: bool) -> Value {
    json!({ "m_defined": true, "m_value": value })
}

#[test]
fn a_stun_leaves_an_immune_enemy_alone_but_its_buff_runs() {
    // What the database and the stage say: the last one that defines it counts.
    for (database, overwritten, immune) in [
        (false, None, false),
        (true, None, true),
        (true, Some(false), false),
        (false, Some(true), true),
    ] {
        let (_root, data) = stage(NCBOW, |level, enemy| {
            enemy["attributes"]["stunImmune"] = defined(database);
            if let Some(value) = overwritten {
                let mut data = CUT[LEVEL]["enemyDbRefs"][1]["overwrittenData"].clone();
                data["attributes"]["stunImmune"] = defined(value);
                level["enemyDbRefs"][0]["overwrittenData"] = data;
            }
        });
        let play = |stunned| {
            let mut b = begin(&data, &[BLOCKER]);
            replay::advance_to(&mut b, 99);
            if stunned {
                let id = find(&b, ENEMY);
                let stun = stunning("stun", Some(Fp::from(1)));
                b.add_buff(id, None, stun).unwrap();
            }
            replay::advance_to(&mut b, 200);
            b
        };
        let (b, control) = (play(true), play(false));
        assert_eq!(rows(&b, 99) == rows(&control, 99), immune, "{database}");
        let on = |r: &&arknights_sim::trace::Record| {
            matches!(
                r.event,
                Event::BuffOn { buff: 1.., .. } | Event::BuffOff { .. }
            )
        };
        let buffs = b.trace().unwrap().iter().filter(on);
        let frames: Vec<_> = buffs.map(|r| r.frame).collect();
        // 31 updates, F100 to F130.
        assert_eq!(frames, [99, 130]);
    }
}

#[test]
fn an_immunity_hides_no_other_flag() {
    let others = [
        "silenceImmune",
        "sleepImmune",
        "frozenImmune",
        "levitateImmune",
        "disarmedCombatImmune",
        "fearedImmune",
        "palsyImmune",
        "attractImmune",
        "teleportImmune",
        "groundBoundImmune",
        "isolateImmune",
    ];
    let play = |value: bool| {
        let (_root, data) = arena(NCBOW, |enemy| {
            for name in others {
                enemy["attributes"][name] = defined(value);
            }
        });
        let mut b = begin(&data, &[BLOCKER]);
        for flag in [
            Flag::HealFree,
            Flag::BlockFree,
            Flag::Invincible,
            Flag::Stunned,
        ] {
            let on = b.fixed_frame_cnt().max(60);
            give(&mut b, ENEMY, on, flag);
            take(&mut b, ENEMY, on + 40);
        }
        b.trace().unwrap().to_vec()
    };
    assert_eq!(play(true), play(false));
}

/// 434EB8C-EC3C, 434E8D4: the lower one of the two frames that its level is between decides, and those of the
/// trust do not. Loading refused an operator with one.
#[test]
fn a_stun_leaves_an_operator_alone_that_is_immune_by_its_frame() {
    const PHASE: &str = "/phases/0/attributesKeyFrames";
    for (frames, at, level, immune) in [
        (PHASE, 0, 1, true),
        (PHASE, 0, 39, true),
        (PHASE, 0, 40, false),
        (PHASE, 1, 39, false),
        (PHASE, 1, 40, true),
        ("/favorKeyFrames", 0, 1, false),
    ] {
        let (root, _) = arena(NCBOW, |_| {});
        let mut spot = shipped(CHARS, SPOT);
        let frames = spot.pointer_mut(frames).unwrap();
        frames[at]["data"]["stunImmune"] = json!(true);
        fs::write(root.0.join(CHARS), json!({ SPOT: spot }).to_string()).unwrap();
        let data = root.data();
        let mut input = input(&[BLOCKER]);
        input.squad[0].level = level;
        let run = Arc::new(Run::load(&data, ID, &PREFABS, &input).unwrap());
        let play = |stunned| {
            let mut b = replay::recorded(Arc::clone(&run), 0);
            replay::advance_to(&mut b, 99);
            if stunned {
                let id = find(&b, OPERATOR);
                let stun = stunning("stun", Some(Fp::from(1)));
                b.add_buff(id, None, stun).unwrap();
            }
            replay::advance_to(&mut b, 200);
            rows(&b, 99)
        };
        assert_eq!(play(true) == play(false), immune, "{at} {level}");
    }
}
