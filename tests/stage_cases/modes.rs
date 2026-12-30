//! Switching the unit mode. Of the admitted units only Spot, with an attack and a heal
//! (src/engine/battle/heal_tests.rs), and char_201_moeshd, with two like attacks, have two executable
//! modes, so these edit the export: a second UnitMode, whose slots name copies of the unit's own
//! components or those of another one.
use crate::common::{CHARS, ID, MIRROR, PREFABS, Root, SABER, SLIME, replay, shipped};
use crate::slots::{
    BAIT, DEMON, Deploy, EMPTY, MELEE, NCBOW, NO_PRE, RANG, SPOT, arena, assert_timed, attack_time,
    input, stage, timed,
};
use crate::stun::{BLOCKER, ENEMY, OPERATOR, Stun, assert_log, find};
use crate::talents::passive;
use crate::unit_modes::{YOKAI, edited, exported, field, mode0, record, squad_cut};
use arknights_sim::engine::{BattleController, EnemyState, Phase, TickEvent};
use arknights_sim::stage::{GameData, Operation, PrefabData, Run};
use arknights_sim::trace::{Event, Record, Trace};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

/// Components of ncbow_2: `Combat` strikes, `Attack` shoots.
const STRIKE: i64 = 2792975598212785165;
const SHOOT: i64 = 6484061600346907661;
const TRIGGER: i64 = 29404822512772109;
/// The second mode, and copies that only it uses.
const MODE: i64 = 9;
const COPIES: [i64; 3] = [1, 2, 3];

pub(super) fn object(record: &mut Value, id: i64) -> &mut Value {
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    objects.find(|o| o[0] == id).unwrap()
}

/// Adds `component` as `id` to the GameObject `owner`.
pub(super) fn add(record: &mut Value, mut component: Value, id: i64, owner: i64) {
    component[0] = json!(id);
    *field(&mut component, "m_GameObject") = json!([0, owner]);
    let links = object(record, owner)[2][0].as_array_mut().unwrap();
    links.push(json!([[0, id]]));
    record.as_array_mut().unwrap().push(component);
}

/// Adds a copy of the component `from` as `id` beside it.
pub(super) fn copy(record: &mut Value, from: i64, id: i64) {
    let mut component = object(record, from).clone();
    let owner = field(&mut component, "m_GameObject")[1].as_i64().unwrap();
    add(record, component, id, owner);
}

/// The GameObject of the component `id`.
fn owner(record: &mut Value, id: i64) -> i64 {
    let component = object(record, id);
    field(component, "m_GameObject")[1].as_i64().unwrap()
}

/// Adds an empty GameObject `id`, with its Transform `id + 1`, beside the GameObject `other`.
fn twin(record: &mut Value, other: i64, id: i64) -> i64 {
    let mut host = object(record, other).clone();
    (host[0], host[2][0]) = (json!(id), json!([]));
    let mut objects = record.as_array().unwrap().iter();
    let place = objects.find(|o| o[1] == "Transform" && o[2][0][1] == other);
    let mut place = place.unwrap().clone();
    *field(&mut place, "m_Children") = json!([]);
    let father = field(&mut place, "m_Father")[1].as_i64().unwrap();
    record.as_array_mut().unwrap().push(host);
    add(record, place, id + 1, id);
    let children = field(object(record, father), "m_Children");
    children.as_array_mut().unwrap().push(json!([0, id + 1]));
    id
}

/// Adds a second mode with these `_combat`, `_attack` and `_attackTrigger`.
fn add_mode(record: &mut Value, slots: [i64; 3]) {
    let first = mode0(record)[0].as_i64().unwrap();
    copy(record, first, MODE);
    let mode = object(record, MODE);
    for (name, id) in ["_combat", "_attack", "_attackTrigger"].iter().zip(slots) {
        *field(mode, name) = json!([0, id]);
    }
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| {
        ["Torappu.Battle.Enemy", "Torappu.Battle.Character"].contains(&o[1].as_str().unwrap())
    });
    let modes = field(unit.unwrap(), "_modes").as_array_mut().unwrap();
    modes.truncate(1);
    modes.push(json!([0, MODE]));
}

/// ncbow_2 with a second mode. Its copies play the clip of the other slot: the event of a strike
/// comes 16 frames after the cast instead of 15, that of a shot 15 instead of 16.
fn ncbow(interrupt: i32, slots: [i64; 3]) -> (Root, PrefabData) {
    let mut r = record("enemy", NCBOW);
    for (from, id) in [STRIKE, SHOOT, TRIGGER].into_iter().zip(COPIES) {
        copy(&mut r, from, id);
    }
    *field(object(&mut r, COPIES[0]), "_animKey") = json!("Attack");
    *field(object(&mut r, COPIES[1]), "_animKey") = json!("Combat");
    for id in [STRIKE, SHOOT, COPIES[0], COPIES[1]] {
        *field(object(&mut r, id), "_interruptAbilityOnDetach") = json!(interrupt);
    }
    add_mode(&mut r, slots);
    edited(&[NCBOW], "enemy", NCBOW, &r)
}

fn begin(data: &GameData, prefabs: &PrefabData, squad: &[Deploy<'_>]) -> BattleController {
    let run = Run::load(data, ID, prefabs, &input(squad)).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

fn switch(b: &mut BattleController, uid: u32, mode: usize) -> bool {
    let id = find(b, uid);
    b.switch_mode(id, mode).unwrap_or_else(|e| panic!("{e}"))
}

/// `character` with a second mode: the attack, trigger, selector and range of Spot.
fn with_melee(character: &str, edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    let mut r = record("character", character);
    let [attack, trigger] = ["_attack", "_attackTrigger"].map(|slot| {
        let id = field(mode0(&mut r), slot)[1].as_i64().unwrap();
        owner(&mut r, id)
    });
    // As below an Attack of char_4173_nowell each trigger has an object of its own. A range on
    // the attack itself would load later and switch off the boxes of the trigger below (2A9448C).
    let beside = twin(&mut r, trigger, 6);
    let spot = record("character", SPOT);
    for (class, id, host) in [
        (MELEE, COPIES[1], attack),
        ("Torappu.Battle.SelectorTrigger", COPIES[2], beside),
        ("Torappu.Battle.BlockedOrAdvancedSelector", 4, beside),
        ("Torappu.Battle.AutoLoadBoxRange", 5, beside),
    ] {
        let mut objects = spot.as_array().unwrap().iter();
        let component = objects.find(|o| o[1] == class).unwrap();
        add(&mut r, component.clone(), id, host);
    }
    add_mode(&mut r, [0, COPIES[1], COPIES[2]]);
    edit(&mut r);
    let enemies = [
        NCBOW,
        SLIME,
        YOKAI,
        "enemy_1000_gopro",
        "enemy_1027_mob",
        SABER,
    ];
    edited(&enemies, "character", character, &r)
}

/// The story of a cast of the old mode, cut after tick `on`, and that of the new mode. If the old
/// one still waited for its event, it receives the first one of the new mode too.
fn story<'a>(
    old: &[(u32, &'a str)],
    on: u32,
    interrupt: i32,
    new: &[(u32, &'a str)],
) -> Vec<(u32, &'a str)> {
    // What has been launched still lands.
    let flies = old.contains(&(123, "launch")) && on >= 123;
    let kept = |&&(frame, word): &&(u32, &str)| frame <= on || (word == "damage" && flies);
    let mut story: Vec<_> = old.iter().filter(kept).copied().collect();
    story.extend((interrupt == 1).then_some((on, "end 1")));
    let waits = !story.iter().any(|&(_, word)| word == "event");
    for &(after, word) in new {
        let times = if word == "event" && waits { 2 } else { 1 };
        story.extend(vec![(on + after, word); times]);
    }
    story.sort_by_key(|&(frame, _)| frame);
    story
}

#[test]
fn a_switch_drops_the_cast_of_an_enemy_and_only_the_flag_records_an_end() {
    let (_root, data) = arena(NCBOW, |_| {});
    let shot = [
        (106, "cast"),
        (106, "1>2"),
        (122, "event"),
        (123, "launch"),
        (126, "damage"),
        (136, "end 0"),
    ];
    // ATTACK exits to MOVE first. The copy is ready although it has never been attached.
    let shot_again = [
        (1, "2>1"),
        (2, "cast"),
        (2, "1>2"),
        (17, "event"),
        (18, "launch"),
        (22, "damage"),
        (32, "end 0"),
    ];
    let strike = [
        (89, "cast"),
        (89, "1>3"),
        (104, "event"),
        (105, "damage"),
        (119, "end 0"),
    ];
    // COMBAT goes on with the enemy still held, so its state does not change.
    let strike_again = [(1, "cast"), (17, "event"), (18, "damage"), (31, "end 0")];
    for interrupt in [0, 1] {
        let (_export, prefabs) = ncbow(interrupt, COPIES);
        let play = |squad, from, on, old: &[_], new: &[_], length| {
            let mut b = begin(&data, &prefabs, &[squad]);
            replay::advance_to(&mut b, on);
            assert!(switch(&mut b, ENEMY, 1));
            replay::advance_to(&mut b, on + length);
            assert_log(&b, ENEMY, from, &story(old, on, interrupt, new));
        };
        // In the wind-up, with the event received, with the arrow in the air, in the recovery.
        for on in [106, 114, 122, 123, 128] {
            play(BAIT, 106, on, &shot, &shot_again, 32);
        }
        let blocked = [&[(89, "block")], &strike[..]].concat();
        for on in [89, 99, 104, 107] {
            play(BLOCKER, 89, on, &blocked, &strike_again, 31);
        }
    }
}

#[test]
fn a_switch_acts_at_once_in_every_phase_of_a_tick() {
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = ncbow(0, COPIES);
    let mut b = begin(&data, &prefabs, &[BAIT]);
    replay::advance_to(&mut b, 122);
    // The event has been received; the arrow is due in phase 7 of F123.
    let id = find(&b, ENEMY);
    let during = |at: TickEvent| {
        let mut b = b.clone();
        b.on_tick(|b, event| {
            if event == at {
                assert!(b.switch_mode(id, 1).unwrap());
            }
        });
        replay::advance_to(&mut b, 126);
        b
    };
    let phases = Phase::ALL.map(TickEvent::Phase);
    let before_poll = [(123, "2>1"), (124, "cast"), (124, "1>2")];
    let before_effect = [(124, "2>1"), (125, "cast"), (125, "1>2")];
    let after_effect = [
        (123, "launch"),
        (124, "2>1"),
        (125, "cast"),
        (125, "1>2"),
        (126, "damage"),
    ];
    for &at in &phases[..3] {
        assert_log(&during(at), ENEMY, 123, &before_poll);
    }
    for at in [&[TickEvent::Tick(id)], &phases[3..7]].concat() {
        assert_log(&during(at), ENEMY, 123, &before_effect);
    }
    for at in [&phases[7..], &[TickEvent::LateTick(id)]].concat() {
        assert_log(&during(at), ENEMY, 123, &after_effect);
    }
}

#[test]
fn an_operator_attacks_on_with_the_new_mode_and_keeps_what_it_holds() {
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = with_melee(SPOT, |_| {});
    let begin = || begin(&data, &prefabs, &[BLOCKER]);
    for (on, old) in [(95, None), (106, Some((106, "event")))] {
        let mut b = begin();
        replay::advance_to(&mut b, on);
        assert!(switch(&mut b, OPERATOR, 1));
        replay::advance_to(&mut b, on + 34);
        let mut expected = vec![(90, "cast"), (90, "1>2")];
        expected.extend(old);
        expected.extend([
            (on + 1, "cast"),
            (on + 17, "event"),
            (on + 18, "damage"),
            (on + 34, "end 0"),
        ]);
        if old.is_none() {
            // The first cast still listens.
            expected.insert(3, (on + 17, "event"));
        }
        assert_log(&b, OPERATOR, 90, &expected);
    }

    // The enemy hits at F52, F105 and F178, and the block lasts: neither the damage nor the holder
    // changes with a switch in between.
    let play = |switched: bool| {
        let mut b = begin();
        replay::advance_to(&mut b, 110);
        if switched {
            assert!(switch(&mut b, OPERATOR, 1));
        }
        replay::advance_to(&mut b, 178);
        let hits = b.trace().unwrap().iter().filter_map(|r| match r.event {
            Event::Hp {
                uid: OPERATOR,
                before,
                after,
            } => Some((r.frame, before, after)),
            _ => None,
        });
        hits.collect::<Vec<_>>()
    };
    let hits = play(true);
    assert_eq!(hits, play(false));
    assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), [52, 105, 178]);
    assert!(hits.windows(2).all(|h| h[0].1 > h[0].2 && h[0].2 == h[1].1));
}

#[test]
fn an_enemy_keeps_its_place_its_holder_and_its_move_to_the_block_position() {
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = ncbow(1, COPIES);
    // On the move to the block position from F89 on, and after the hit of F107.
    for on in [90, 112] {
        let mut b = begin(&data, &prefabs, &[BLOCKER]);
        replay::advance_to(&mut b, on);
        let play = |switched: bool| {
            let mut b = b.clone();
            if switched {
                assert!(switch(&mut b, ENEMY, 1));
            }
            replay::advance_to(&mut b, on + 60);
            let kept = b.trace().unwrap().iter().filter(|r| match r.event {
                Event::UnitEnd { uid, .. } | Event::Modify { uid, .. } => uid == ENEMY,
                Event::Block { .. } | Event::Unblock { .. } | Event::UnblockAll { .. } => true,
                _ => false,
            });
            kept.cloned().collect::<Vec<_>>()
        };
        assert!(play(true) == play(false), "{on}");
    }
}

#[test]
fn the_next_search_uses_the_selector_of_the_new_mode() {
    // Ranger shoots flyers first; the strike of Spot reaches only ground targets.
    let (_export, prefabs) = with_melee(RANG, |_| {});
    let input = input(&[(RANG, 30, (5, 7), 2)]);
    let run = Run::load(&MIRROR, "main_00-05", &prefabs, &input).unwrap();
    let mut b = replay::recorded(Arc::new(run), 0);
    // (frame, whether the target flies, whether the cast launched)
    let casts = |b: &BattleController, from: u32| {
        let (mut flyers, mut casts) = (Vec::new(), Vec::new());
        let id = b.operators().next().unwrap().0;
        let ranger = b.instance_uid(id);
        for r in b.trace().unwrap() {
            match &r.event {
                Event::Create { uid, key, .. } if key == YOKAI => flyers.push(*uid),
                Event::Cast { uid, target, .. } if *uid == ranger => {
                    casts.push((r.frame, flyers.contains(target), false));
                }
                Event::Launch { source, .. } if *source == ranger => {
                    casts.last_mut().unwrap().2 = true;
                }
                _ => {}
            }
        }
        casts.retain(|&(frame, ..)| frame >= from);
        casts
    };
    replay::advance_to(&mut b, 2290);
    let ranger = b.instance_uid(b.operators().next().unwrap().0);
    let mut other = b.clone();
    replay::advance_to(&mut other, 2350);
    let shots = [(2286, true, true), (2316, true, true), (2346, true, false)];
    assert_eq!(casts(&other, 2286), shots);

    // Nothing on the ground is in range until F2315, and the flyer is still there.
    assert!(switch(&mut b, ranger, 1));
    replay::advance_to(&mut b, 2314);
    assert_log(&b, ranger, 2287, &[(2291, "2>1")]);
    // The way back finds the flyer at once.
    let mut back = b.clone();
    assert!(switch(&mut back, ranger, 0));
    replay::advance_to(&mut back, 2315);
    assert_eq!(casts(&back, 2287), [(2315, true, false)]);
    replay::advance_to(&mut b, 2346);
    let strikes = [(2315, false, false), (2345, false, false)];
    assert_eq!(casts(&b, 2287), strikes);
}

#[test]
fn a_trigger_keeps_its_deadline_across_switches() {
    let (_root, data) = arena(NCBOW, |_| {});
    let [combat, attack, trigger] = COPIES;
    // The search of F106 makes F109 the next one of that trigger.
    for (slots, there_and_back, cast) in [
        ([combat, attack, trigger], true, 109),
        ([combat, attack, trigger], false, 108),
        // Both modes name one trigger, as in enemy_1511_mdrock.
        ([combat, attack, TRIGGER], false, 109),
    ] {
        let (_export, prefabs) = ncbow(0, slots);
        let mut b = begin(&data, &prefabs, &[BAIT]);
        replay::advance_to(&mut b, 106);
        assert!(switch(&mut b, ENEMY, 1));
        assert!(!there_and_back || switch(&mut b, ENEMY, 0));
        replay::advance_to(&mut b, 109);
        let mut expected = vec![(106, "cast"), (106, "1>2"), (107, "2>1")];
        expected.extend([(cast, "cast"), (cast, "1>2")]);
        assert_log(&b, ENEMY, 106, &expected);
    }

    // An operator searches in ATTACK too: it finds nothing before the deadline and goes idle.
    let (_export, prefabs) = with_melee(SPOT, |_| {});
    let mut b = begin(&data, &prefabs, &[BLOCKER]);
    replay::advance_to(&mut b, 90);
    assert!(switch(&mut b, OPERATOR, 1) && switch(&mut b, OPERATOR, 0));
    replay::advance_to(&mut b, 93);
    let expected = [
        (90, "cast"),
        (90, "1>2"),
        (91, "2>1"),
        (93, "cast"),
        (93, "1>2"),
    ];
    assert_log(&b, OPERATOR, 90, &expected);
}

#[test]
fn an_ability_of_both_modes_is_detached_and_ready_again() {
    // Four previews (279B320/B92C) and one enemy template (2A2DCA0).
    const ENEMY: u32 = 7;
    let (_root, data) = arena(NCBOW, |_| {});
    // The second mode swaps the slots of the first. The shot that never got its event listens too
    // when the strike gets one, but only once when it is cast again itself.
    let (_export, prefabs) = ncbow(1, [SHOOT, STRIKE, TRIGGER]);
    let mut b = begin(&data, &prefabs, &[BAIT, (SPOT, 118, (1, 1), 2)]);
    replay::advance_to(&mut b, 114);
    assert!(switch(&mut b, ENEMY, 1));
    // It is detached with what is left of its cooldown, before it is attached with none.
    let end = b.trace().unwrap().last().unwrap();
    assert!(
        matches!(end.event, Event::CastEnd { before, after, .. } if before > 0 && after == before)
    );
    replay::advance_to(&mut b, 167);
    let expected = [
        (106, "cast"),
        (106, "1>2"),
        (114, "end 1"),
        (115, "2>1"),
        // The strike from ATTACK.
        (116, "cast"),
        (116, "1>2"),
        (119, "block"),
        (131, "event"),
        (131, "event"),
        (132, "damage"),
        (146, "end 0"),
        (147, "2>1"),
        // The shot, in COMBAT and long before F179, when its first period would end.
        (148, "cast"),
        (148, "1>3"),
        (164, "event"),
        (165, "launch"),
        (166, "damage"),
    ];
    assert_log(&b, ENEMY, 106, &expected);
}

#[test]
fn a_switch_to_the_current_or_a_missing_mode_changes_nothing() {
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = ncbow(1, COPIES);
    let mut b = begin(&data, &prefabs, &[BAIT]);
    replay::advance_to(&mut b, 114);
    let mut plain = b.clone();
    for mode in [0, 2, usize::MAX] {
        assert!(!switch(&mut b, ENEMY, mode));
    }
    let mut switched = b.clone();
    assert!(switch(&mut switched, ENEMY, 1));
    let trace = switched.trace().unwrap().to_vec();
    assert!(!switch(&mut switched, ENEMY, 1));
    assert_eq!(switched.trace().unwrap(), trace);
    // The clone takes the other mode without the original.
    for battle in [&mut b, &mut plain, &mut switched] {
        replay::advance_to(battle, 200);
    }
    assert_eq!(b.trace(), plain.trace());
    assert_ne!(b.trace(), switched.trace());
}

#[test]
fn a_stunned_unit_decides_again_with_the_mode_it_was_switched_to() {
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = ncbow(1, COPIES);
    let mut b = begin(&data, &prefabs, &[BAIT]);
    replay::advance_to(&mut b, 110);
    let id = find(&b, ENEMY);
    b.stun(id);
    replay::advance_to(&mut b, 115);
    assert!(b.switch_mode(id, 1).unwrap());
    replay::advance_to(&mut b, 120);
    let (_, enemy) = b.enemies().next().unwrap();
    assert_eq!(enemy.state(), Some(EnemyState::Stun));
    b.end_stun(id);
    replay::advance_to(&mut b, 138);
    let expected = [
        (106, "cast"),
        (106, "1>2"),
        (111, "end 1"),
        (111, "2>4"),
        (121, "4>1"),
        // Without the switch it would shoot at F179.
        (122, "cast"),
        (122, "1>2"),
        (137, "event"),
        (137, "event"),
        (138, "launch"),
    ];
    assert_log(&b, ENEMY, 106, &expected);
}

#[test]
fn an_old_clip_plays_on_until_its_cast_end_or_the_state_starts_another() {
    let (_root, data) = arena(NCBOW, |_| {});
    for interrupt in [0, 1] {
        let (_export, prefabs) = ncbow(interrupt, COPIES);
        let mut b = begin(&data, &prefabs, &[BAIT]);
        replay::advance_to(&mut b, 121);
        switch_as_the_event_comes(&b, interrupt == 1);
    }
}

fn switch_as_the_event_comes(b: &BattleController, ends: bool) {
    // The event is due at the end of F122.
    let id = find(b, ENEMY);
    let phases = Phase::ALL.map(TickEvent::Phase);
    for at in [&phases[..], &[TickEvent::LateTick(id)]].concat() {
        let mut b = b.clone();
        b.on_tick(|b, event| {
            if event == at {
                assert!(b.switch_mode(id, 1).unwrap());
            }
        });
        replay::advance_to(&mut b, 141);
        // The poll of F122 goes to MOVE, whose clip has no event.
        let moves = if phases[..3].contains(&at) { 122 } else { 123 };
        // Otherwise the clip runs on, unless the cast end plays Idle (306BB34). LateTick follows
        // the animation of its unit.
        let late = at == TickEvent::LateTick(id);
        let comes = late || (moves == 123 && !ends);
        let mut expected = vec![(122, "end 1"); usize::from(ends)];
        expected.insert(0, (122, "event"));
        expected.retain(|&(_, word)| word != "event" || comes);
        expected.extend([
            (moves, "2>1"),
            (moves + 1, "cast"),
            (moves + 1, "1>2"),
            (moves + 16, "event"),
        ]);
        expected.extend((!comes).then_some((moves + 16, "event")));
        expected.push((moves + 17, "launch"));
        assert_log(&b, ENEMY, 122, &expected);
    }
}

/// ncbow_2 with a second mode, whose shot plays the 30 ticks of `Combat` scaled up to `cap` and
/// gets its event at `event`.
fn late_event(event: f32, cap: f32) -> (Root, PrefabData) {
    let bits = |value: f32| format!("{:08x}", value.to_bits());
    let mut unit = record("enemy", NCBOW);
    copy(&mut unit, SHOOT, COPIES[1]);
    let shot = object(&mut unit, COPIES[1]);
    *field(shot, "_animKey") = json!("Combat");
    *field(shot, "_maxAnimScale") = json!(bits(cap));
    add_mode(&mut unit, [STRIKE, COPIES[1], TRIGGER]);
    let mut bake = record("bake", NCBOW);
    let mut events = bake["events"].as_array_mut().unwrap().iter_mut();
    events.find(|e| e[1] == "Combat").unwrap()[2] = json!([bits(event)]);
    let root = exported(&[NCBOW], |kind, name| match (kind, name) {
        ("enemy", NCBOW) => Some(unit.clone()),
        ("bake", NCBOW) => Some(bake.clone()),
        _ => None,
    });
    let data = root.prefabs();
    (root, data)
}

#[test]
fn a_cast_end_cuts_a_late_event_only_if_it_plays_the_end_animation() {
    let play = |data: &GameData, prefabs: &PrefabData, withdraw: bool, end: u32| {
        let mut input = input(&[BAIT]);
        if withdraw {
            input.operations.push(Operation {
                stamp: (57f32 / 30.).to_bits(),
                op: 1,
                ..input.operations[0]
            });
        }
        let run = Run::load(data, ID, prefabs, &input).unwrap_or_else(|e| panic!("{e}"));
        let mut b = replay::recorded(Arc::new(run), 0);
        // The shot of F33 never gets its event and still listens; that of the second mode is cast at
        // F43, and its wait of 30 ticks runs out in phase 7 of F72.
        replay::advance_to(&mut b, 41);
        assert!(switch(&mut b, ENEMY, 1));
        replay::advance_to(&mut b, end);
        b
    };
    // A cast lasts as long as its period, 30.4 ticks. The event comes in phase 9 of F72, unless
    // the loss of the target has ended the cast, which clears the cooldown only afterwards.
    let (_root, data) = arena(NCBOW, attack_time(30.4 / 30.));
    let (_export, prefabs) = late_event(0.97, 2.);
    let kept = [(72, "launch"), (72, "event"), (73, "end 0"), (74, "2>1")];
    assert_log(&play(&data, &prefabs, false, 74), ENEMY, 44, &kept);
    let lost = [(72, "end 3"), (73, "2>1")];
    assert_log(&play(&data, &prefabs, true, 74), ENEMY, 44, &lost);
    // The finish at F73 finds less than half a tick left, clears it first and plays nothing
    // (306BBB0-BBDC before 306B934), so the clip runs on to an event still later.
    let (_export, prefabs) = late_event(1., 2.);
    let ready = [(72, "launch"), (73, "end 0"), (73, "event"), (74, "2>1")];
    assert_log(&play(&data, &prefabs, false, 74), ENEMY, 44, &ready);
    // 71,557,888 of half a tick's 71,582,720 left is not less by the tolerance (99E9828).
    let (_root, data) = arena(NCBOW, attack_time(1.01666));
    let waits = [(72, "launch"), (73, "end 0"), (74, "2>1")];
    assert_log(&play(&data, &prefabs, false, 74), ENEMY, 44, &waits);
    // The finish at F103 finds the cooldown over by the tolerance, 77,000 raw of 2 s, but the cast
    // is shorter than the period by more than that, so it plays (306B9F0).
    let (_root, data) = arena(NCBOW, attack_time(2.000016));
    let (_export, prefabs) = late_event(1., 2.000004);
    let shorter = [(102, "launch"), (103, "end 0"), (104, "2>1")];
    assert_log(&play(&data, &prefabs, false, 104), ENEMY, 44, &shorter);
}

#[test]
fn a_second_index_of_one_mode_is_that_mode() {
    let (_root, data) = arena(NCBOW, |_| {});
    let mut r = record("enemy", NCBOW);
    let first = mode0(&mut r)[0].as_i64().unwrap();
    copy(&mut r, first, MODE);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Enemy").unwrap();
    *field(unit, "_modes") = json!([[0, first], [0, first], [0, MODE], [0, MODE]]);
    let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &r);
    let mut b = begin(&data, &prefabs, &[BAIT]);
    replay::advance_to(&mut b, 114);
    let trace = b.trace().unwrap().to_vec();
    assert!(!switch(&mut b, ENEMY, 1));
    // An equal copy is another mode.
    assert!(switch(&mut b, ENEMY, 2) && !switch(&mut b, ENEMY, 3) && !switch(&mut b, ENEMY, 2));
    assert!(switch(&mut b, ENEMY, 1) && !switch(&mut b, ENEMY, 0));
    // Its abilities are those of the first mode, whose flag is clear.
    assert_eq!(b.trace().unwrap(), trace);
    replay::advance_to(&mut b, 116);
    assert_log(&b, ENEMY, 107, &[(115, "2>1"), (116, "cast"), (116, "1>2")]);
}

/// `key` with the empty ability of yokai added.
fn with_empty(key: &str, edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    let yokai = record("enemy", YOKAI);
    let empty = yokai.as_array().unwrap().iter().find(|o| o[1] == EMPTY);
    let mut r = record("enemy", key);
    let owner = field(mode0(&mut r), "m_GameObject")[1].as_i64().unwrap();
    add(&mut r, empty.unwrap().clone(), COPIES[0], owner);
    edit(&mut r);
    edited(&[key], "enemy", key, &r)
}

/// The period of ncbow_2 in ticks.
const PERIOD: u32 = 72;

#[test]
fn a_held_enemy_casts_the_empty_ability_of_its_new_mode_at_once() {
    let (_root, data) = arena(NCBOW, |_| {});
    // The strike of F89 gets its event at the end of F104, hits in F105 and ends in F119.
    for (interrupt, on, event) in [
        // The clip of the strike runs on, and its event ends the wait of the new cast.
        (0, 95, Some(104)),
        // It has already had its event, which comes once.
        (0, 104, None),
        (0, 110, None),
        // The cast end replaces the clip.
        (1, 95, None),
        // Between two strikes.
        (0, 125, None),
    ] {
        let (_export, prefabs) = with_empty(NCBOW, |r| {
            *field(object(r, STRIKE), "_interruptAbilityOnDetach") = json!(interrupt);
            add_mode(r, [COPIES[0], 0, 0]);
        });
        let mut b = begin(&data, &prefabs, &[BLOCKER]);
        replay::advance_to(&mut b, on);
        assert!(switch(&mut b, ENEMY, 1));
        let cast = on + 1;
        replay::advance_to(&mut b, cast + PERIOD);
        let mut expected = vec![(on, 0, "end 1"); usize::from(interrupt == 1)];
        expected.push((cast, 3, "cast"));
        // The strike still listens too.
        expected.extend(event.iter().flat_map(|&at| [(at, 9, "event"); 2]));
        let effect = event.map_or(cast + PERIOD - 1, |at| at + 1);
        expected.extend([
            (effect, 7, "effect"),
            (cast + PERIOD, 7, "cast"),
            (cast + PERIOD, 7, "end 0"),
        ]);
        let mut actual = timed(&b, ENEMY, on);
        // What the strike did in the tick before the switch.
        actual.retain(|(frame, phase, _)| *frame > on || *phase == 0);
        let actual: Vec<_> = actual
            .iter()
            .map(|(f, p, w)| (*f, *p, w.as_str()))
            .collect();
        assert_eq!(actual, expected, "{interrupt} {on}");
    }
}

#[test]
fn a_held_enemy_stays_held_without_a_combat_ability_and_walks_on_when_released() {
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = ncbow(1, [0, COPIES[1], COPIES[2]]);
    // The first strike is that of F89.
    let held = begin(&data, &prefabs, &[BLOCKER]);
    for (on, cut) in [(95, &[(95, 0, "end 1")][..]), (125, &[])] {
        let mut b = held.clone();
        replay::advance_to(&mut b, on);
        assert!(switch(&mut b, ENEMY, 1));
        // It neither shoots its blocker nor leaves it.
        replay::advance_to(&mut b, 220);
        let calm = |b: &BattleController| {
            let mut words = timed(b, ENEMY, on);
            words.retain(|(frame, phase, _)| *frame > on || *phase == 0);
            words
        };
        let words = |list: &[(u32, usize, &str)]| {
            let own = list.iter().map(|&(f, p, w)| (f, p, w.to_string()));
            own.collect::<Vec<_>>()
        };
        assert_eq!(calm(&b), words(cut), "{on}");
        let freed =
            |r: &Record| matches!(r.event, Event::Unblock { .. } | Event::UnblockAll { .. });
        assert!(!b.trace().unwrap().iter().any(freed));

        // A mode with a Combat ability strikes in the next tick, not as a first attack.
        let mut back = b.clone();
        assert!(switch(&mut back, ENEMY, 0));
        replay::advance_to(&mut back, 221);
        assert_eq!(calm(&back), words(&[cut, &[(221, 3, "cast")]].concat()));

        // Released, it returns to MOVE in its next tick and acts in the one after.
        let operator = find(&b, OPERATOR);
        b.stun(operator);
        replay::advance_to(&mut b, 223);
        let free = [(221, 3, "3>1"), (222, 3, "cast"), (222, 3, "1>2")];
        assert_eq!(calm(&b), words(&[cut, &free].concat()), "{on}");
    }
}

#[test]
fn a_blocker_catches_an_enemy_only_while_its_mode_has_a_combat_ability() {
    let (_root, data) = arena(NCBOW, |_| {});
    // An `_attack` does not make it blockable either.
    for slots in [[0; 3], [0, COPIES[1], COPIES[2]]] {
        let (_export, prefabs) = ncbow(1, slots);
        let mut b = begin(&data, &prefabs, &[BLOCKER]);
        replay::advance_to(&mut b, 40);
        assert!(switch(&mut b, ENEMY, 1));
        // A blocker searches every third tick: two searches pass with the enemy beside it.
        let near = |b: &BattleController| {
            let (x, y) = b.enemies().next().unwrap().1.map_position();
            (x - 1.).hypot(y - 1.) < 0.7
        };
        while !near(&b) {
            b.on_tick(|_, _| {});
        }
        let frame = b.fixed_frame_cnt();
        replay::advance_to(&mut b, frame + 6);
        assert!(near(&b));
        let blocked = |b: &BattleController| {
            let mut events = b.trace().unwrap().iter().map(|r| &r.event);
            events.any(|e| matches!(e, Event::Block { enemy: ENEMY, .. }))
        };
        assert!(!blocked(&b), "{slots:?}");
        if slots == [0; 3] {
            // Since it dropped its shot it has only walked.
            assert_timed(&b, ENEMY, 41, &[(41, 3, "2>1")]);
        }
        // The next search catches it once it can fight.
        assert!(switch(&mut b, ENEMY, 0));
        replay::advance_to(&mut b, frame + 9);
        assert!(blocked(&b), "{slots:?}");
    }
}

#[test]
fn an_enemy_that_loses_its_combat_ability_as_it_is_caught_enters_combat_and_waits() {
    // Deployed after the enemy, the operator searches after the move of the same tick.
    let (_root, data) = arena(NCBOW, |_| {});
    let (_export, prefabs) = ncbow(1, [0; 3]);
    let mut b = begin(&data, &prefabs, &[(SPOT, 85, (1, 1), 1)]);
    let caught = |b: &BattleController| {
        let mut events = b.trace().unwrap().iter().map(|r| &r.event);
        events.any(|e| matches!(e, Event::Block { .. }))
    };
    while !caught(&b) {
        b.on_tick(|_, _| {});
    }
    let (frame, uid) = (
        b.fixed_frame_cnt(),
        b.instance_uid(b.enemies().next().unwrap().0),
    );
    assert!(switch(&mut b, uid, 1));
    replay::advance_to(&mut b, frame + 60);
    assert_timed(&b, uid, 0, &[(frame + 1, 3, "1>3")]);
    let operator = b.operators().next().unwrap().0;
    b.stun(operator);
    replay::advance_to(&mut b, frame + 63);
    // The operator lets go after the enemy has moved.
    assert_timed(&b, uid, frame + 2, &[(frame + 62, 3, "3>1")]);
}

#[test]
fn an_enemy_attacks_from_move_beside_an_empty_combat_ability() {
    const ENEMY: u32 = 7;
    let (_root, data) = arena(NCBOW, |_| {});
    let shot = [
        (106, 3, "cast"),
        (106, 3, "1>2"),
        (122, 9, "event"),
        (123, 7, "effect"),
        (123, 7, "hit"),
        (126, 3, "hit"),
        (136, 7, "end 0"),
        (137, 3, "2>1"),
    ];
    let strike = [
        (106, 3, "cast"),
        (106, 3, "1>2"),
        (121, 9, "event"),
        (122, 7, "effect"),
        (122, 7, "hit"),
        (136, 7, "end 0"),
        (137, 3, "2>1"),
    ];
    for (attack, attacks) in [(SHOOT, &shot[..]), (STRIKE, &strike)] {
        let (_export, prefabs) = with_empty(NCBOW, |r| {
            let mode = mode0(r);
            *field(mode, "_combat") = json!([0, COPIES[0]]);
            *field(mode, "_attack") = json!([0, attack]);
        });
        // Blocked in F109.
        let mut b = begin(&data, &prefabs, &[BAIT, (SPOT, 108, (1, 1), 2)]);
        let cast = 138;
        replay::advance_to(&mut b, cast + 12);
        let mut freed = b.clone();
        replay::advance_to(&mut b, cast + PERIOD);
        let empty = [
            (cast, 3, "cast"),
            (cast, 3, "1>3"),
            (cast + PERIOD - 1, 7, "effect"),
            (cast + PERIOD, 7, "cast"),
            (cast + PERIOD, 7, "end 0"),
        ];
        assert_timed(&b, ENEMY, 106, &[attacks, &empty].concat());

        // The stuns end the block and the empty cast. The attack of F106 is ready PERIOD ticks
        // later and cast in the next one, as without a block (27C35FC, 27C36B0).
        let enemy = find(&freed, ENEMY);
        let blocker = freed.operators().last().unwrap().0;
        freed.stun(blocker);
        freed.stun(enemy);
        replay::advance_to(&mut freed, cast + 20);
        freed.end_stun(enemy);
        replay::advance_to(&mut freed, 200);
        let mut next = timed(&freed, ENEMY, cast + 1);
        next.retain(|(_, _, word)| word == "cast");
        assert_eq!(
            next,
            [(106 + PERIOD + 1, 3, "cast".into())],
            "the cooldown of _attack runs on while _combat casts"
        );
    }
}

#[test]
fn a_flying_enemy_never_casts_an_empty_ability() {
    let (_root, data) = stage(YOKAI, |level, _| {
        level["routes"][0]["motionMode"] = json!(1)
    });
    let (_export, prefabs) = with_empty(YOKAI, |r| add_mode(r, [COPIES[0], 0, 0]));
    let mut b = begin(&data, &prefabs, &[BLOCKER]);
    replay::advance_to(&mut b, 60);
    assert!(switch(&mut b, ENEMY, 1));
    replay::advance_to(&mut b, 200);
    assert_timed(&b, ENEMY, 0, &[]);
}

/// 70-p54 battle 0 as the client played it: its input, and of its rows what comes, goes and is logged.
fn captured() -> Trace {
    // Those of an operator behind the time of its attack.
    const SLOTS: &str = "0 0 0 0 0 4294967296 0 4294967296 0 0 0 0 300647710720 0 0 0 0 4294967296 0 \
        4294967296000 0 4294967296 0 0 4294967296 4294967296 4294967296 4294967296 4294967296";
    let rows = format!(
        "trace 4 26-12-23-16-37-55-81331393
stage main_00-01
run seed=78182649
member 2147483695 char_284_spot 0 1 4 0 0 1
member 2147483784 char_381_bubble 0 1 8 0 0 1
member 2147483652 char_503_rang 0 1 0 0 -1 0
member 2147483667 char_501_durin 0 1 19 0 -1 0
op 40bffff4 0 2147483695 2 2 1
op 41baaa9f 0 2147483784 2 3 1
op 41f26657 0 2147483652 1 2 1
op 4200665e 2 2147483695 2 2 0
op 4224aaa0 0 2147483667 1 3 0
F 0
- state 0 1 0 0
- state 1 2 0 0
F 156
7 create 3 enemy_1007_slime 0 2 41000000 40000000
F 180
5 deploy 4 2147483695 char_284_spot 40000000 40000000 1
5 panel 4 4539780431872 4539780431872 717259538432 974957576192 42949672960 64424509440 8589934592 4294967296 429496729600 5153960960 {SLOTS}
5 log 9 0 - 0 0 0 0 - 0 0 0 c1700000 3f800000 - -
F 490
7 create 7 enemy_1007_slime 0 3 4104b296 3ff2d42c
F 551
7 create 8 enemy_1007_slime 0 3 4100559b 3fe5e69b
F 679
7 log 3 2 enemy_1007_slime 3 0 0 0 - 0 0 0 00000000 00000000 2 -
F 700
5 deploy 9 2147483784 char_381_bubble 40400000 40000000 1
5 panel 9 5772436045824 5772436045824 837518622720 1047972020224 0 73014444032 12884901888 4294967296 429496729600 5153960960 {SLOTS}
5 log 9 0 - 0 0 0 0 - 0 0 0 c1880000 3f800000 - -
F 885
7 create 12 enemy_1007_slime 0 4 4100c505 3fe59b3d
F 907
7 create 13 enemy_1007_slime 0 4 41023a93 400e8588
F 908
7 log 3 2 enemy_1007_slime 7 0 0 0 - 0 0 0 00000000 00000000 2 -
F 909
5 deploy 14 2147483652 char_503_rang 40000000 3f800000 1
5 panel 14 2345052143616 2345052143616 691489734656 197568495616 0 30064771072 4294967296 4294967296 429496729600 4294967296 {SLOTS}
5 log 9 0 - 0 0 0 0 - 0 0 0 c0e00000 3f800000 - -
F 963
7 buff_new 4 1 4 spot_s_1
7 buff_on 4 1
F 1016
7 log 3 2 enemy_1007_slime 8 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1037
7 create 16 enemy_1007_slime 0 5 40f74880 400c816f
F 1235
5 deploy 19 2147483667 char_501_durin 40400000 3f800000 0
5 panel 19 2452426326016 2452426326016 1069446856704 154618822656 42949672960 51539607552 4294967296 4294967296 429496729600 6871947776 {SLOTS}
5 log 9 0 - 0 0 0 0 - 0 0 0 c1400000 00000000 - -
F 1295
7 log 3 2 enemy_1007_slime 12 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1344
3 log 3 2 enemy_1007_slime 13 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1371
7 create 26 enemy_1007_slime 0 6 4101b22d 4004a71e
F 1393
7 create 28 enemy_1007_slime 0 6 40fbfbe7 3ff71759
F 1414
3 buff_off 4 1
F 1433
7 log 3 2 enemy_1007_slime 16 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1583
7 create 29 enemy_1007_slime 0 7 40fb59b4 3ff4fdf4
F 1605
7 create 30 enemy_1007_slime 0 7 40fd81d8 400ff141
F 1720
3 log 3 2 enemy_1007_slime 26 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1774
7 log 3 2 enemy_1007_slime 28 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1916
3 log 3 2 enemy_1007_slime 29 0 0 0 - 0 0 0 00000000 00000000 2 -
F 1940
7 create 40 enemy_1002_nsabr 0 9 41000000 40000000
F 2004
7 log 3 2 enemy_1007_slime 30 0 0 0 - 0 0 0 00000000 00000000 2 -
F 2456
3 log 3 2 enemy_1002_nsabr 40 0 0 0 - 0 0 0 00000000 00000000 2 -
F 2486
7 log 1 0 - 0 0 0 0 - 0 0 0 00000000 00000000 1 -
7 state 2 3 46 1
"
    );
    Trace::parse(&rows).unwrap()
}

/// The same switch_mode board is harmless until Spot actually uses the skill.
#[test]
fn a_refused_board_mode_is_reported_at_the_cast_not_at_load() {
    use arknights_sim::engine::BattleError;
    use arknights_sim::trace::{differences, relative, simulate};
    let mut r = record("character", SPOT);
    let unit = r
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o[1] == "Torappu.Battle.Character")
        .unwrap();
    let second = field(unit, "_modes")[1][1].as_i64().unwrap();
    let invalid = r[0][0].clone();
    *field(object(&mut r, second), "_animatorHooker") = json!([0, invalid]);
    let root = exported(&[], |kind, key| {
        ((kind, key) == ("character", SPOT)).then(|| r.clone())
    });
    let prefabs = PrefabData::open_over(&root.0, &PREFABS).unwrap();
    let mut reference = captured();
    let h = &reference.header;
    let start = |input| {
        let run = Run::load(&MIRROR, &h.stage_id, &prefabs, input).unwrap();
        let mut b = BattleController::new(h.seed);
        b.start_game(Arc::new(run));
        b
    };
    let mut uncast = h.input.clone();
    uncast.operations.retain(|op| op.op != 2);
    let mut control = start(&uncast);
    for _ in 0..5000 {
        if control.game().unwrap().checked_result().unwrap().is_some() {
            break;
        }
        control.on_tick(|_, _| {});
    }
    assert!(control.game().unwrap().checked_result().unwrap().is_some());

    let mut b = start(&h.input);
    crate::common::replay::advance_to(&mut b, 962);
    let id = b.operators().find(|(_, m)| m.character == SPOT).unwrap().0;
    let manual = b.switch_mode(id, 1).unwrap_err();
    assert!(b.game().unwrap().checked_result().unwrap().is_none());
    let before = b.clone();
    b.on_tick(|_, _| {});
    let arknights_sim::engine::BattleError::Mode(first) =
        b.game().unwrap().checked_result().unwrap_err()
    else {
        panic!("expected a refused mode");
    };
    assert_eq!(
        (first.frame, first.uid, first.unit.as_str(), first.mode),
        (963, b.instance_uid(id), SPOT, 1)
    );
    assert_eq!(first.reason().to_string(), manual.to_string());
    assert!(before.game().unwrap().checked_result().unwrap().is_none());
    crate::common::replay::advance_to(&mut b, 970);
    let arknights_sim::engine::BattleError::Mode(later) =
        b.game().unwrap().checked_result().unwrap_err()
    else {
        panic!("lost the original refusal");
    };
    assert_eq!(later.frame, 963);
    assert_eq!(later.reason().to_string(), manual.to_string());

    let normal = Run::load(&MIRROR, &h.stage_id, &PREFABS, &h.input).unwrap();
    let mut control = BattleController::new(h.seed);
    control.record_trace();
    control.start_replay(Arc::new(normal), true);
    while control.game().unwrap().checked_result().unwrap().is_none() {
        assert!(control.fixed_frame_cnt() < 5000);
        control.on_tick(|_, _| {});
    }
    let mut records = control.trace().unwrap().to_vec();
    relative(&mut records);
    // Every row of a kind that is told there, and of the panels those of the units that are.
    let kind = |r: &Record| {
        let unit = match r.event {
            Event::Panel { uid, .. } => uid,
            _ => 0,
        };
        (std::mem::discriminant(&r.event), unit)
    };
    let shown: HashSet<_> = reference.records.iter().map(kind).collect();
    let told = records.iter().filter(|r| shown.contains(&kind(r)));
    assert_eq!(told.cloned().collect::<Vec<_>>(), reference.records);
    reference.records = records;
    let run = simulate(&reference.header, &MIRROR, &prefabs, 5000, true).unwrap();
    let error = run.result.unwrap_err();
    assert!(matches!(error, BattleError::Mode(_)));
    let message = error.to_string();
    for field in [SPOT, "mode 1", "F963", "_animatorHooker"] {
        assert!(message.contains(field), "{message}");
    }
    assert_eq!(message.matches("_animatorHooker").count(), 1);
    assert_eq!(run.frame, 963);
    let normal = simulate(&reference.header, &MIRROR, &PREFABS, 5000, true).unwrap();
    assert!(normal.result.unwrap().is_some());
    assert_eq!(normal.trace.unwrap().records, reference.records);
    let partial = run.trace.unwrap();
    let before = |rows: &[Record]| rows.partition_point(|r| r.frame < run.frame);
    let actual = &partial.records[..before(&partial.records)];
    let expected = &reference.records[..before(&reference.records)];
    assert_eq!(actual, expected);
    let late = &expected[expected.partition_point(|r| r.frame <= 500)..];
    let changes = differences(late, actual);
    assert!(changes.len() > 1 && changes.iter().all(|d| d.frame < 963));
}

/// The reason for refusing a mode, which leaves the unit as it was.
fn refused(b: &mut BattleController, uid: u32, mode: usize) -> String {
    let id = find(b, uid);
    let mut plain = b.clone();
    let reason = b.switch_mode(id, mode).unwrap_err().to_string();
    let end = b.fixed_frame_cnt() + 60;
    for battle in [&mut *b, &mut plain] {
        replay::advance_to(battle, end);
    }
    assert!(b.trace() == plain.trace());
    reason
}

#[test]
fn a_mode_that_cannot_run_is_refused_with_its_reason() {
    let (_root, data) = arena(NCBOW, |_| {});
    let bubble = "char_381_bubble";
    let mut b = begin(&data, &PREFABS, &[(bubble, 1, (1, 1), 1)]);
    replay::advance_to(&mut b, 100);
    assert!(switch(&mut b, OPERATOR, 1));
    assert!(!switch(&mut b, OPERATOR, 2));

    // A hooker of the mode would replace the key that the ability plays. That of a GameObject is none.
    for hooker in [json!(COPIES[2]), record("character", SPOT)[0][0].clone()] {
        let (_export, prefabs) = with_melee(SPOT, |r| {
            *field(object(r, MODE), "_animatorHooker") = json!([0, hooker]);
        });
        let mut b = begin(&data, &prefabs, &[BLOCKER]);
        replay::advance_to(&mut b, 100);
        let message = refused(&mut b, OPERATOR, 1);
        let reason = format!("{SPOT}._modes[1]._animatorHooker: require null");
        assert!(message.contains(&reason), "{message}");
    }

    // The _attack as _combat would bring the operator into COMBAT.
    let (_export, prefabs) = with_melee(SPOT, |r| {
        *field(object(r, MODE), "_combat") = json!([0, COPIES[1]]);
    });
    let mut b = begin(&data, &prefabs, &[BLOCKER]);
    replay::advance_to(&mut b, 100);
    assert!(switch(&mut b, OPERATOR, 1));

    // A board that only the second mode receives, from a trait that counts as talent "1".
    let mut cut = squad_cut();
    cut[CHARS][SPOT] = shipped(CHARS, SPOT);
    let spot = &mut cut[CHARS][SPOT];
    let mut candidate = spot["talents"][0]["candidates"][0].clone();
    let fields = candidate.as_object_mut().unwrap();
    fields.retain(|name, _| {
        name != "tokenKey" && name != "isHideTalent" && name != "name" && name != "description"
    });
    candidate["unlockCondition"] = json!({ "phase": 0, "level": 1 });
    candidate["blackboard"] = json!([{ "key": "attack@x", "value": 1 }]);
    spot["trait"] = json!({ "candidates": [candidate] });
    let root = Root::write(&cut);
    let game = root.data();
    let (_export, prefabs) = with_melee(SPOT, |r| {
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let talent = objects.find(|o| o[1] == "Torappu.Battle.Talent").unwrap();
        *field(talent, "_attackBlackboardModeIndex") = json!(1);
        passive(r, &[]);
    });
    let mut b = begin(&game, &prefabs, &[(SPOT, 1, (3, 5), 1)]);
    replay::advance_to(&mut b, 40);
    let uid = b.instance_uid(b.operators().next().unwrap().0);
    assert!(switch(&mut b, uid, 1));

    // The attack time of the enemy decides about the second mode only: the first one strikes
    // with a copy that no NoPreOneshotAnimation replaces.
    let mut r = record("enemy", DEMON);
    let slots = ["_combat", "_attack", "_attackTrigger"];
    let slots = slots.map(|name| field(mode0(&mut r), name)[1].as_i64().unwrap());
    let mut strike = object(&mut r, slots[0]).clone();
    *field(&mut strike, "_animKey") = json!("Attack_NoPre");
    let mode = mode0(&mut r);
    *field(mode, "_combat") = json!([0, COPIES[0]]);
    let owner = field(mode, "m_GameObject")[1].as_i64().unwrap();
    add(&mut r, strike, COPIES[0], owner);
    add_mode(&mut r, slots);
    assert!(r.as_array().unwrap().iter().any(|o| o[1] == NO_PRE));
    let (_export, prefabs) = edited(&[DEMON], "enemy", DEMON, &r);
    let (_root, data) = arena(DEMON, |enemy| {
        attack_time(0.4)(enemy);
        enemy["attributes"]["attackSpeed"] = json!({ "m_defined": true, "m_value": 600. });
    });
    let mut b = begin(&data, &prefabs, &[BLOCKER]);
    replay::advance_to(&mut b, 10);
    let uid = b.instance_uid(b.enemies().next().unwrap().0);
    assert!(switch(&mut b, uid, 1));
    replay::advance_to(&mut b, 90);
}

#[test]
fn a_unit_that_has_left_cannot_switch() {
    let (_root, data) = arena(NCBOW, |enemy| {
        enemy["attributes"]["atk"]["m_value"] = json!(9000);
    });
    let mut b = begin(&data, &PREFABS, &[BLOCKER]);
    replay::advance_to(&mut b, 5);
    let operator = find(&b, OPERATOR);
    replay::advance_to(&mut b, 106);
    assert_eq!(b.operators().count(), 0);
    let call = AssertUnwindSafe(|| b.switch_mode(operator, 0));
    let message = *catch_unwind(call)
        .unwrap_err()
        .downcast::<String>()
        .unwrap();
    assert!(message.contains("requires a deployed operator or a living enemy"));
}
