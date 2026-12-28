//! The stunned flag of enemies and operators, given by buffs from outside between ticks.
use crate::common::{ID, PREFABS, SLIME, replay};
use crate::slots::{BAIT, Deploy, NCBOW, RANG, SPOT, arena, attack_time, input, stage};
use arknights_sim::engine::{
    BattleController, Buff, EnemyState, Flag, Fp, GameResult, InstanceId, Phase, TickEvent,
};
use arknights_sim::stage::{GameData, Operation, Run};
use arknights_sim::trace::Event;
use serde_json::json;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

/// On (1,1), facing the way the enemy walks.
pub(super) const BLOCKER: Deploy<'static> = (SPOT, 1, (1, 1), 1);
/// Two previews (279B320/B92C), one temporary enemy (2A2DCA0), then the F1 operator and enemy.
pub(super) const OPERATOR: u32 = 4;
pub(super) const ENEMY: u32 = 5;
/// An enemy of F1 comes into BORN and leaves it in its first update.
const BIRTH: [(u32, &str); 2] = [(1, "-1>6"), (2, "6>1")];

fn begin(data: &GameData, squad: &[Deploy<'_>], withdraw: Option<u32>) -> BattleController {
    let mut input = input(squad);
    if let Some(frame) = withdraw {
        input.operations.push(Operation {
            stamp: (frame as f32 / 30.).to_bits(),
            op: 1,
            ..input.operations[0]
        });
    }
    let run = Run::load(data, ID, &PREFABS, &input).unwrap();
    replay::recorded(Arc::new(run), 0)
}

pub(super) fn find(b: &BattleController, uid: u32) -> InstanceId {
    let mut ids = b.enemies().map(|(id, _)| id);
    let mut operators = b.operators().map(|(id, _)| id);
    let is = |id: &InstanceId| b.instance_uid(*id) == uid;
    ids.find(is).or_else(|| operators.find(is)).unwrap()
}

/// A buff that only stuns.
pub(super) fn stunning(key: &str, lifetime: Option<Fp>) -> Buff {
    Buff {
        key: key.into(),
        lifetime,
        modifiers: vec![],
        flags: vec![Flag::Stunned],
    }
}

pub(super) trait Stun {
    fn stun(&mut self, id: InstanceId);
    fn end_stun(&mut self, id: InstanceId);
}
impl Stun for BattleController {
    fn stun(&mut self, id: InstanceId) {
        self.add_buff(id, None, stunning("stun", None)).unwrap();
    }
    fn end_stun(&mut self, id: InstanceId) {
        assert!(self.remove_buff_by_key(id, "stun"));
    }
}

/// Stuns `uid` after tick `on` until after tick `off`.
fn stun(b: &mut BattleController, uid: u32, on: u32, off: u32) {
    replay::advance_to(b, on);
    let id = find(b, uid);
    b.stun(id);
    replay::advance_to(b, off);
    b.end_stun(id);
}

/// What happens to `unit` from tick `from` on, in order.
fn log(b: &BattleController, unit: u32, from: u32) -> Vec<(u32, String)> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= from);
    let word = |event: &Event| {
        Some(match *event {
            Event::UnitState { uid, from, to } if uid == unit => format!("{from}>{to}"),
            Event::CastEnd { uid, reason, .. } if uid == unit => format!("end {reason}"),
            Event::Cast { uid, .. } if uid == unit => "cast".into(),
            Event::AnimEvent { uid, .. } if uid == unit => "event".into(),
            Event::Launch { source, .. } if source == unit => "launch".into(),
            Event::Modify {
                source,
                target_type: 0,
                ..
            } if source == unit => "damage".into(),
            Event::Block { uid, enemy, .. } if uid == unit || enemy == unit => "block".into(),
            Event::Unblock { uid, enemy, .. } if uid == unit || enemy == unit => "free".into(),
            Event::UnblockAll { uid, ref enemies } if uid == unit || enemies.contains(&unit) => {
                "free all".into()
            }
            _ => return None,
        })
    };
    records
        .filter_map(|r| Some((r.frame, word(&r.event)?)))
        .collect()
}

#[track_caller]
pub(super) fn assert_log(b: &BattleController, unit: u32, from: u32, expected: &[(u32, &str)]) {
    let actual = log(b, unit, from);
    let actual: Vec<_> = actual.iter().map(|(f, w)| (*f, w.as_str())).collect();
    assert_eq!(actual, expected);
}

#[test]
fn a_stun_cuts_an_enemy_shot_at_any_point_and_its_cooldown_runs_on() {
    let (_root, data) = arena(NCBOW, |_| {});
    // The shot of F106; the next is due at F179 with or without a stun.
    let shot = [
        (106, "cast"),
        (106, "1>2"),
        (122, "event"),
        (123, "launch"),
        (126, "damage"),
    ];
    let next = [(179, "cast"), (179, "1>2")];
    // In the wind-up, with the arrow in the air and in the recovery.
    for (on, before, after) in [(114, 2, 2), (123, 4, 5), (128, 5, 5)] {
        let mut b = begin(&data, &[BAIT], None);
        stun(&mut b, ENEMY, on, on + 4);
        replay::advance_to(&mut b, 179);
        let cut = [(on + 1, "end 1"), (on + 1, "2>4")];
        let expected = [
            &shot[..before],
            &cut,
            &shot[before..after],
            &[(on + 5, "4>1")],
            &next,
        ]
        .concat();
        assert_log(&b, ENEMY, 106, &expected);
    }
    // Ready long before the end: the tick that sees the flag cleared only returns to MOVE.
    let mut b = begin(&data, &[BAIT], None);
    stun(&mut b, ENEMY, 114, 189);
    replay::advance_to(&mut b, 191);
    let expected = [(190, "4>1"), (191, "cast"), (191, "1>2")];
    assert_log(&b, ENEMY, 116, &expected);
}

#[test]
fn a_cut_shot_still_listens_for_the_next_event_of_its_unit() {
    let (_root, data) = arena(NCBOW, |_| {});
    // Cut in the wind-up. The clip is gone with it, so nothing comes at F122.
    let cut = [
        (106, "cast"),
        (106, "1>2"),
        (111, "end 1"),
        (111, "2>4"),
        (117, "4>1"),
    ];
    // Another ability strikes: both receive its event, but only the strike acts on it.
    let strike = [
        (119, "block"),
        (120, "cast"),
        (120, "1>3"),
        (135, "event"),
        (135, "event"),
        (136, "damage"),
        (150, "end 0"),
    ];
    // The same ability shoots again: it is registered already and listens once.
    let shot = [(179, "cast"), (179, "1>2"), (195, "event"), (196, "launch")];
    let blocked = [BAIT, (SPOT, 118, (1, 1), 2)];
    for (squad, end, then) in [(&blocked[..], 150, &strike[..]), (&[BAIT], 196, &shot)] {
        let mut b = begin(&data, squad, None);
        let enemy = 2 * squad.len() as u32 + 3;
        stun(&mut b, enemy, 110, 116);
        replay::advance_to(&mut b, end);
        assert_log(&b, enemy, 106, &[&cut, then].concat());
    }
}

#[test]
fn a_stunned_walker_keeps_its_velocity_and_steps_one_tick_after_the_return() {
    // Native 30-p50 battle 1, UID 49: 1>4 at F773 without a step, 4>1 at F804 still in place,
    // the first step at F805; the velocity never changes in between.
    let (_root, data) = arena(SLIME, |_| {});
    let mut b = begin(&data, &[], None);
    // Empty deck: uid 1 is the temporary body (2A2DCA0), uid 2 the walker.
    stun(&mut b, 2, 60, 90);
    replay::advance_to(&mut b, 92);
    let ticks: Vec<_> = b
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match r.event {
            Event::UnitEnd {
                state,
                position,
                velocity,
                ..
            } if r.frame >= 60 => Some((state, position, velocity)),
            _ => None,
        })
        .collect();
    let (_, position, velocity) = ticks[0];
    assert_eq!(ticks[1..31], [(4, position, velocity); 30]);
    assert_eq!(ticks[31], (1, position, velocity));
    assert!(ticks[32].0 == 1 && ticks[32].1 != position);
    let expected = [&BIRTH[..], &[(61, "1>4"), (91, "4>1")]].concat();
    assert_log(&b, 2, 1, &expected);
}

#[test]
fn a_wait_and_the_move_to_the_block_position_run_on_during_a_stun() {
    let (_root, data) = stage(SLIME, |level, _| {
        let points = level["routes"][0]["checkpoints"].as_array_mut().unwrap();
        points.truncate(1);
        let mut wait = points[0].clone();
        points[0]["position"] = json!({ "row": 1, "col": 1 });
        wait["type"] = json!(1);
        wait["time"] = json!(3.);
        points.push(wait);
    });
    let arrival = |b: &BattleController, index| {
        let ticks = b.trace().unwrap().iter();
        let mut frames = ticks.filter_map(|r| match r.event {
            Event::UnitEnd { cursor, .. } if cursor == index => Some(r.frame),
            _ => None,
        });
        frames.next()
    };
    let mut free = begin(&data, &[], None);
    replay::advance_to(&mut free, 400);
    let (start, end) = (arrival(&free, 1).unwrap(), arrival(&free, 2).unwrap());
    let mut b = begin(&data, &[], None);
    stun(&mut b, 2, start + 10, end + 10);
    assert_eq!(arrival(&b, 2), Some(end));

    // Blocked at F69 near the centre of the tile, it is moved for 0.2 s.
    let (_root, data) = arena(SLIME, |_| {});
    let play = |stunned| {
        let mut b = begin(&data, &[(SPOT, 68, (1, 1), 1)], None);
        replay::advance_to(&mut b, 70);
        let (id, _) = b.enemies().next().unwrap();
        if stunned {
            b.stun(id);
        }
        let positions = (70..80).map(|_| {
            b.on_tick(|_, _| {});
            b.enemies().next().unwrap().1.map_position()
        });
        (
            positions.collect::<Vec<_>>(),
            log(&b, b.instance_uid(id), 69),
        )
    };
    let (free, stunned) = (play(false), play(true));
    assert_eq!(stunned.0, free.0);
    assert!(stunned.1.contains(&(71, "3>4".into())));
    assert!(stunned.0[0] != stunned.0[1] && stunned.0[1] != stunned.0[9]);
}

#[test]
fn a_stunned_enemy_stays_held_and_strikes_two_ticks_after_the_flag_is_cleared() {
    let (_root, data) = arena(NCBOW, |_| {});
    // F59 plus the period of 73 ticks is F132. As native 30-p50 battle 1, UID 119: end 1, then
    // 3>4 in the same tick, then 4>1.
    for (off, back) in [(130, 162), (169, 171)] {
        let mut b = begin(&data, &[BLOCKER], None);
        stun(&mut b, ENEMY, 99, off);
        replay::advance_to(&mut b, back);
        let mut expected = vec![(100, "end 1"), (100, "3>4"), (off + 1, "4>1")];
        // The entry of COMBAT casts if it is ready by then, before its row.
        let entry = [(back, "cast"), (off + 2, "1>3")];
        expected.extend(entry);
        expected.sort_by_key(|&(frame, _)| frame);
        assert_log(&b, ENEMY, 90, &expected);
    }
}

#[test]
fn a_stunned_operator_releases_all_and_blocks_none_until_it_is_back() {
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[BLOCKER], None);
    stun(&mut b, OPERATOR, 99, 109);
    replay::advance_to(&mut b, 127);
    let expected = [
        (90, "cast"),
        (90, "1>2"),
        (100, "end 1"),
        (100, "2>5"),
        (100, "free all"),
        (110, "5>1"),
        (110, "block"),
        // F90 plus the period of 37 ticks: the cooldown ran on.
        (127, "cast"),
        (127, "1>2"),
    ];
    assert_log(&b, OPERATOR, 90, &expected);
    // The enemy goes on with its cast of F89.
    let expected = [
        (100, "free all"),
        (104, "event"),
        (105, "damage"),
        (110, "block"),
        (119, "end 0"),
    ];
    assert_log(&b, ENEMY, 90, &expected);
}

#[test]
fn a_stunned_operator_follows_the_native_timeline() {
    // Native 55-a battle 3, UID 123 (Spot), with F1664 as F90: a stun of 1 s comes before the poll
    // of F1665 (#775506-775513), ends after that of F1695 (#780454, 780455), and F1696 returns to
    // IDLE (#780613). The cut cast still listens, but the one of F1701 is
    // of the same ability, so its event comes once. The period there is 36 ticks: it is ready
    // before the search period of three ticks lets it search.
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[BLOCKER], None);
    replay::advance_to(&mut b, 90);
    let id = find(&b, OPERATOR);
    b.add_buff(id, None, stunning("stun", Some(Fp::from(1))))
        .unwrap();
    replay::advance_to(&mut b, 144);
    let off = b.trace().unwrap().iter();
    let off = off.filter(|r| matches!(r.event, Event::BuffOff { uid: OPERATOR, .. }));
    let off: Vec<_> = off.map(|r| (r.frame, r.phase)).collect();
    assert_eq!(off, [(121, Some(Phase::ObjectFixedUpdate))]);
    let expected = [
        (90, "cast"),
        (90, "1>2"),
        (91, "end 1"),
        (91, "2>5"),
        (91, "free all"),
        (122, "5>1"),
        (122, "block"),
        (127, "cast"),
        (127, "1>2"),
        (143, "event"),
        (144, "damage"),
    ];
    assert_log(&b, OPERATOR, 90, &expected);
}

#[test]
fn a_ready_operator_attacks_one_tick_after_it_returns_to_idle() {
    let (_root, data) = arena(NCBOW, |_| {});
    // The enemy is stunned too, which keeps it on the tile. It can still be blocked.
    let mut b = begin(&data, &[BLOCKER], None);
    replay::advance_to(&mut b, 99);
    let ids = [OPERATOR, ENEMY].map(|uid| find(&b, uid));
    ids.map(|id| b.stun(id));
    // The search period of the blocker ran on from F89, so F152 searches again.
    replay::advance_to(&mut b, 151);
    b.end_stun(ids[0]);
    replay::advance_to(&mut b, 153);
    let expected = [
        (100, "end 1"),
        (100, "2>5"),
        (100, "free all"),
        (152, "5>1"),
        (152, "block"),
        (153, "cast"),
        (153, "1>2"),
    ];
    assert_log(&b, OPERATOR, 91, &expected);
    let expected = [
        (100, "free all"),
        (100, "end 1"),
        (100, "3>4"),
        (152, "block"),
    ];
    assert_log(&b, ENEMY, 91, &expected);
}

#[test]
fn a_cast_that_ends_after_the_state_poll_does_not_chain_into_a_stun() {
    // A period as long as the cast: in COMBAT since F130, it chains from the finish at F157.
    let (_root, data) = arena(NCBOW, attack_time(0.9));
    let squad = [(RANG, 39, (2, 1), 2), (SPOT, 100, (1, 1), 2)];
    let mut b = begin(&data, &squad, None);
    replay::advance_to(&mut b, 156);
    let (id, _) = b.enemies().next().unwrap();
    for (stunned, expected) in [
        (false, [(157, "cast"), (157, "end 0")]),
        (true, [(157, "end 0"), (158, "3>4")]),
    ] {
        let mut b = b.clone();
        b.on_tick(|b, event| {
            if event == TickEvent::Phase(Phase::CoroutineSimulateTick) && stunned {
                b.stun(id);
            }
        });
        b.on_tick(|_, _| {});
        assert_log(&b, b.instance_uid(id), 157, &expected);
    }
}

#[test]
fn deployment_ends_in_a_stun_and_a_stunned_operator_can_withdraw() {
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[BLOCKER], Some(80));
    replay::advance_to(&mut b, 5);
    let (id, member) = b.operators().next().unwrap();
    assert_eq!((member.card, member.character.as_str()), (1, SPOT));
    b.stun(id);
    replay::advance_to(&mut b, 80);
    assert_log(&b, OPERATOR, 1, &[(1, "-1>7"), (32, "7>5"), (80, "5>-1")]);
    assert_eq!(b.operators().count(), 0);
    let mut rest = b.trace().unwrap().iter().filter(|r| r.frame == 80);
    assert!(rest.any(|r| matches!(r.event, Event::Card { from: 2, to: 3, .. })));

    let mut b = begin(&data, &[BLOCKER], None);
    stun(&mut b, OPERATOR, 5, 20);
    replay::advance_to(&mut b, 32);
    assert_log(&b, OPERATOR, 1, &[(1, "-1>7"), (32, "7>1")]);
}

#[test]
fn a_stunned_unit_dies_as_usual_and_the_wave_is_accounted_for() {
    // Spot strikes at F90, F127, ... for 15; the third strike kills.
    let (_root, data) = arena(NCBOW, |enemy| {
        enemy["attributes"]["maxHp"]["m_value"] = json!(40);
    });
    let finish = |stunned: bool| {
        let mut b = begin(&data, &[BLOCKER], None);
        if stunned {
            replay::advance_to(&mut b, 149);
            let id = find(&b, ENEMY);
            b.stun(id);
        }
        while b.game().unwrap().result().is_none() {
            b.on_tick(|_, _| {});
        }
        b
    };
    let (free, b) = (finish(false), finish(true));
    let end = |b: &BattleController| (b.fixed_frame_cnt(), b.game().unwrap().counts());
    assert_eq!(b.game().unwrap().result(), Some(GameResult::Win));
    assert_eq!(end(&b), end(&free));
    let words = log(&b, ENEMY, 149);
    let words: Vec<_> = words.iter().map(|(_, w)| w.as_str()).collect();
    // The entry of DEAD releases the block.
    assert_eq!(words, ["3>4", "free", "4>5", "5>-1"]);

    // The hits of F52 and F105 kill Spot, the second one while it is stunned.
    let (_root, data) = arena(NCBOW, |enemy| {
        enemy["attributes"]["atk"]["m_value"] = json!(900);
    });
    let mut b = begin(&data, &[BLOCKER], None);
    replay::advance_to(&mut b, 99);
    let operator = find(&b, OPERATOR);
    b.stun(operator);
    replay::advance_to(&mut b, 105);
    let expected = [
        (100, "end 1"),
        (100, "2>5"),
        (100, "free all"),
        (105, "5>6"),
        (105, "6>-1"),
    ];
    assert_log(&b, OPERATOR, 91, &expected);
    // The body is still there, but the call is refused; so is one after its recycling.
    for frame in [105, 140] {
        replay::advance_to(&mut b, frame);
        let call = AssertUnwindSafe(|| b.remove_buff_by_key(operator, "stun"));
        let message = catch_unwind(call).unwrap_err();
        let message = message.downcast::<String>().unwrap();
        assert!(message.contains("requires a deployed operator or a living enemy"));
    }
}

#[test]
fn a_flag_never_seen_changes_nothing_and_clones_keep_their_own() {
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[BLOCKER], None);
    replay::advance_to(&mut b, 99);
    let mut plain = b.clone();
    let mut other = b.clone();
    for uid in [OPERATOR, ENEMY] {
        let id = find(&b, uid);
        b.stun(id);
        b.end_stun(id);
        other.stun(id);
    }
    let mut stunned = other.clone();
    for battle in [&mut b, &mut plain, &mut other, &mut stunned] {
        replay::advance_to(battle, 170);
    }
    let calm = b.trace().unwrap().iter();
    let calm = calm.filter(|r| {
        !matches!(
            r.event,
            Event::BuffNew { .. } | Event::BuffOn { .. } | Event::BuffOff { .. }
        )
    });
    assert!(calm.eq(plain.trace().unwrap()));
    assert_eq!(other.trace(), stunned.trace());
    let states = |b: &BattleController| b.enemies().next().unwrap().1.state();
    assert_eq!(
        [states(&b), states(&other)],
        [Some(EnemyState::Combat), Some(EnemyState::Stun)]
    );
}

#[test]
fn an_exit_ends_the_cast_and_the_move_to_the_block_position() {
    // The spawn offset makes the block position of the operator lie within reach of the exit.
    let slime = [(SPOT, 56, (1, 1), 2)];
    let shooter = [BAIT, (SPOT, 107, (1, 1), 2)];
    let end = |key, squad: &[Deploy<'_>], stunned: bool, from, end: u32, expected: &[_]| {
        let (_root, data) = stage(key, |level, enemy| {
            level["randomSeed"] = json!(36);
            let route = &mut level["routes"][0];
            route["checkpoints"] = json!([]);
            route["endPosition"] = json!({ "row": 1, "col": 1 });
            route["spawnRandomRange"]["x"] = json!(0.5);
            if key == NCBOW {
                enemy["attributes"]["moveSpeed"]["m_value"] = json!(0.9);
            }
        });
        let mut b = begin(&data, squad, None);
        replay::advance_to(&mut b, 55);
        let (id, _) = b.enemies().next().unwrap();
        if stunned {
            b.stun(id);
        }
        replay::advance_to(&mut b, end);
        let uid = b.instance_uid(id);
        assert_log(&b, uid, from, expected);
        assert_eq!(b.enemies().next().unwrap().1.state(), None);
        // The displacement stops where it is; the exit direction of an inner tile is zero.
        let position = b.enemies().next().unwrap().1.map_position();
        replay::advance_to(&mut b, end + 10);
        assert_eq!(b.enemies().next().unwrap().1.map_position(), position);
        assert_log(&b, uid, end + 1, &[]);
        b
    };
    // REACH_EXIT 7 is refused in STUN, which FinishMe leaves for -1.
    let expected = [(56, "1>4"), (57, "block"), (61, "4>-1"), (61, "free")];
    let expected = [&BIRTH[..], &expected].concat();
    end(SLIME, &slime, true, 1, 61, &expected);
    // The entry of REACH_EXIT releases the block.
    let combat = [
        (57, "block"),
        (58, "cast"),
        (58, "1>3"),
        (61, "end 1"),
        (61, "free"),
        (61, "3>7"),
        (61, "7>-1"),
    ];
    let combat = [&BIRTH[..], &combat].concat();
    let attack = [
        (106, "cast"),
        (106, "1>2"),
        (108, "block"),
        (114, "end 1"),
        (114, "free"),
        (114, "2>7"),
        (114, "7>-1"),
    ];
    for (b, frames) in [
        (end(SLIME, &slime, false, 1, 61, &combat), 3),
        (end(NCBOW, &shooter, false, 106, 114, &attack), 8),
    ] {
        // The cooldown also falls in the tick of the exit, before the cast ends.
        let mut full = None;
        let mut left = None;
        for r in b.trace().unwrap() {
            match r.event {
                Event::Cast { uid, cooldown, .. } if uid != OPERATOR || frames == 3 => {
                    full = Some(cooldown);
                }
                Event::CastEnd {
                    reason: 1, before, ..
                } => left = Some(before),
                _ => {}
            }
        }
        let step = b.delta_play_time_fp().raw_value();
        assert_eq!(left.unwrap(), full.unwrap() - frames * step);
    }
}

#[test]
fn an_enemy_stunned_at_birth_leaves_born_first() {
    let (_root, data) = arena(SLIME, |_| {});
    let mut b = begin(&data, &[], None);
    replay::advance_to(&mut b, 1);
    let (id, enemy) = b.enemies().next().unwrap();
    assert_eq!(enemy.state(), Some(EnemyState::Born));
    b.stun(id);
    let states = (2..=4).map(|_| {
        b.on_tick(|_, _| {});
        b.enemies().next().unwrap().1.state().unwrap()
    });
    let expected = [EnemyState::Move, EnemyState::Stun, EnemyState::Stun];
    assert!(states.eq(expected));
}

#[test]
fn an_operator_stunned_while_it_is_deployed_releases_what_it_holds() {
    // It searches from the frame after its deployment on, every third one, and asks for the flag,
    // not the state (2B68DB4-CC).
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[(SPOT, 95, (1, 1), 1)], None);
    replay::advance_to(&mut b, 100);
    let id = b.operators().next().map(|(id, _)| id).unwrap();
    let uid = b.instance_uid(id);
    b.stun(id);
    replay::advance_to(&mut b, 110);
    b.end_stun(id);
    replay::advance_to(&mut b, 126);
    let expected = [
        (95, "-1>7"),
        (96, "block"),
        (101, "free all"),
        (111, "block"),
        (126, "7>1"),
    ];
    assert_log(&b, uid, 95, &expected);
}

#[test]
fn a_stunned_operator_lets_every_enemy_it_holds_walk_on() {
    let (_root, data) = stage(SLIME, |level, _| {
        level["waves"][0]["fragments"][0]["actions"][0]["count"] = json!(2);
    });
    let mut b = begin(&data, &[BLOCKER], None);
    let states = |b: &BattleController| -> Vec<_> { b.enemies().map(|(_, e)| e.state()).collect() };
    while states(&b) != [Some(EnemyState::Combat); 2] {
        b.on_tick(|_, _| {});
    }
    let id = find(&b, OPERATOR);
    b.stun(id);
    b.on_tick(|_, _| {});
    let frame = b.fixed_frame_cnt();
    for (id, _) in b.enemies() {
        let words = log(&b, b.instance_uid(id), frame);
        assert_eq!(words[0], (frame, "free all".into()));
    }
    // Both casts have ended by then.
    replay::advance_to(&mut b, frame + 60);
    assert_eq!(states(&b), [Some(EnemyState::Move); 2]);
}

#[test]
fn a_flag_set_after_the_state_poll_leaves_the_hit_of_that_tick() {
    let (_root, data) = arena(NCBOW, |_| {});
    let mut b = begin(&data, &[BLOCKER], None);
    replay::advance_to(&mut b, 104);
    let id = find(&b, ENEMY);
    b.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::CoroutineSimulateTick) {
            b.stun(id);
        }
    });
    b.on_tick(|_, _| {});
    let expected = [(105, "damage"), (106, "end 1"), (106, "3>4")];
    assert_log(&b, ENEMY, 105, &expected);
}
