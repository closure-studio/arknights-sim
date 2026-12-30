use super::ability_tests::{SPOT, captured_battle, input};
use super::buff_tests::{buff, flagged, struck, stunning};
use super::side_tests::{DATA, advance_until, events, start};
use super::*;
use crate::engine::{Attribute, Flag, InstanceId, Operation as Op, PlayerSide, TickEvent};
use crate::entity::{ATTRIBUTES, AttributeRow, ComponentKey, DamageType};
use crate::stage::{Input, Operation, SpSource};
use crate::trace::{Header, Trace};
use std::panic::{AssertUnwindSafe, catch_unwind};

const BUBBLE: &str = "char_381_bubble";
const CARDIGAN: &str = "char_209_ardign";
const CROISSANT: &str = "char_201_moeshd";
const HUNG: &str = "char_226_hmau";
const REFERENCE: &str = "stage main_00-01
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
";
/// 80-p55 battle 2: Steward is UID 607, Croissant 633 and Hung 667.
const REPLACED: &str = "stage main_01-01
run seed=78182649
member 2147483652 char_503_rang 0 1 0 0 -1 0
member 2147483784 char_381_bubble 0 1 8 0 0 1
member 2147483798 char_210_stward 0 1 0 0 0 1
member 2147483800 char_201_moeshd 0 1 0 0 0 1
member 2147483799 char_226_hmau 0 1 0 0 0 1
op 3f7ffff0 0 2147483652 2 6 3
op 4185554d 0 2147483784 3 5 3
op 4205554d 0 2147483798 4 6 3
op 42515548 0 2147483800 3 6 3
op 42795546 2 2147483784 3 5 0
op 4289fff7 0 2147483799 3 4 3
op 42affff5 1 2147483798 4 6 0
";
/// 15 s in raw, and what a tick leaves of them (71-p54c battle 0 #46370, #46454).
const LIFETIME: i64 = 64_424_509_440;
const NEXT: i64 = 64_281_344_000;

pub(super) fn sp(b: &BattleController, id: InstanceId) -> i64 {
    b.unit(id).sp.value().raw_value()
}

pub(super) fn run_to(b: &mut BattleController, frame: u32) {
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
}

/// `character` with its first skill on (2,2) at F1, then `ops` as `(frame, op)`, some of them in one
/// frame, where no enemy comes.
pub(super) fn alone(
    character: &str,
    ops: &[(u32, u8)],
    edit: impl FnOnce(&mut Run),
) -> BattleController {
    alone_on(character, (2, 2), ops, edit)
}

pub(super) fn alone_on(
    character: &str,
    tile: (i32, i32),
    ops: &[(u32, u8)],
    edit: impl FnOnce(&mut Run),
) -> BattleController {
    let mut input = input(&[(character, 1, tile, 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
    let deploy = input.operations[0];
    let op = |(i, &(frame, op)): (usize, &(u32, u8))| Operation {
        stamp: ((frame as f32 + (i + 1) as f32 * 0.05) / 30.).to_bits(),
        op,
        ..deploy
    };
    input.operations.extend(ops.iter().enumerate().map(op));
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    edit(&mut run);
    let mut b = start(run);
    run_to(&mut b, 1);
    b
}

pub(super) fn only(b: &BattleController) -> InstanceId {
    b.operators().next().unwrap().0
}

/// The same at F40. Its SP has been full since F31, just as a point came, so that the next one takes
/// a whole second.
fn charged(character: &str, ops: &[(u32, u8)]) -> (BattleController, InstanceId) {
    let mut b = alone(character, ops, |_| {});
    run_to(&mut b, 31);
    let id = only(&b);
    fill(&mut b, id);
    run_to(&mut b, 40);
    (b, id)
}

/// 70-p54 battle 0 with its SKILL at `frame`, of the member on `line`, or without it.
fn captured(cast: Option<(u32, &str)>) -> BattleController {
    const SKILL: &str = "op 4200665e 2 2147483695 2 2 0\n";
    let without = REFERENCE.replace(SKILL, "");
    let with = cast.map(|(frame, member)| {
        let stamp = frame as f32 / 30.;
        let of = |line: &&str| {
            let word = line
                .strip_prefix("op ")
                .and_then(|line| line.split(' ').next());
            word.is_none_or(|word| f32::from_bits(u32::from_str_radix(word, 16).unwrap()) < stamp)
        };
        let mut lines: Vec<_> = without.lines().collect();
        let at = lines.iter().take_while(|line| of(line)).count();
        let row = format!("op {:08x} 2 {member} 2 2 0", stamp.to_bits());
        lines.insert(at, &row);
        lines.join("\n") + "\n"
    });
    captured_battle(10, with.as_ref().unwrap_or(&without))
}

pub(super) fn fill(b: &mut BattleController, id: InstanceId) {
    let sp = &mut b.unit_mut(id).sp;
    sp.set(Fp::from(sp.max));
}

/// The rows of `uid` from `frame` on, each behind its frame. Blocking, flights, panels and gains of SP are not
/// shown, and of the log only its departure with the reason.
pub(super) fn rows(b: &BattleController, uid: u32, frame: u32) -> Vec<String> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let header = Header {
        stage_id: "s".into(),
        seed: 0,
        resource: "test".into(),
        input: Input::default(),
    };
    let records = records.cloned().collect();
    let text = Trace { header, records }.to_string();
    let mut frame = "";
    let row = |line| {
        if let Some(next) = str::strip_prefix(line, "F ") {
            frame = next;
            return None;
        }
        let words: Vec<_> = line.split(' ').collect();
        let own = uid.to_string();
        if words[1] == "log" {
            let left = words[2] == "3" && words[5] == own;
            return left.then(|| format!("{frame} {} log 3 {own} {}", words[0], words[15]));
        }
        let shown = [
            "unit_state",
            "sp",
            "cast",
            "cast_end",
            "effect",
            "anim_event",
            "buff_new",
            "buff_on",
            "buff_off",
        ];
        let shown = shown.contains(&words[1]) && words[2] == own;
        // Of the SP only what is paid.
        let sp = |at: usize| words[at].parse::<i64>().unwrap();
        let gained = words[1] == "sp" && sp(3) < sp(4);
        let shown = shown && !gained;
        shown.then(|| format!("{frame} {line}"))
    };
    text.lines().skip(3).filter_map(row).collect()
}

/// The writes of the HP of `uid` from `frame` on: the frame and the HP before and after it.
fn writes(b: &BattleController, uid: u32, frame: u32) -> Vec<(u32, i64, i64)> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let write = |r: &crate::trace::Record| match r.event {
        Event::Hp {
            uid: own,
            before,
            after,
        } if own == uid => Some((r.frame, before, after)),
        _ => None,
    };
    records.filter_map(write).collect()
}

/// `sp52` of 60-p53, 70-p54 and 71-p54c, battle 0: every change of the SP of UID 14 (Spot, F180)
/// and UID 19 (Bubble, F700). The frames before the cast are the same in all three.
#[test]
fn sp_changes_in_the_captured_frames() {
    let mut count = 0;
    for (word, cast, resumed) in [
        ("4201fff8", 975, 1456),
        ("4200665e", 963, 1444),
        ("4200aaa3", 965, 1446),
    ] {
        let gains = |frames: &[(u32, u32)], from: i64| {
            let frames = frames.iter();
            let frames = frames.flat_map(|&(first, last)| (first..=last).step_by(30));
            let gain = |(sp, frame)| (frame, 3, sp << 32);
            (from + 1..).zip(frames).map(gain).collect::<Vec<_>>()
        };
        let mut spot = gains(&[(210, 480), (511, 931)], 15);
        spot.push((cast, 5, 0));
        spot.extend(gains(&[(resumed, resumed + 1020)], 0));
        let bubble = gains(&[(730, 1000), (1031, 2051)], 0);
        count += spot.len() + bubble.len();

        let mut b = captured_battle(10, &REFERENCE.replace("op 4200665e", &format!("op {word}")));
        let mut seen: [Vec<(u32, i32, i64)>; 2] = [vec![], vec![]];
        let mut last = [15 << 32, 0];
        while b.game().unwrap().result().is_none() {
            b.on_tick(|b, event| {
                let phase = match event {
                    TickEvent::Phase(Phase::BattleSystems) => 3,
                    TickEvent::Phase(Phase::PhysicsAndDialog) => 5,
                    _ => return,
                };
                let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
                for id in ids {
                    let Some(i) = [14, 19].iter().position(|&uid| uid == b.instance_uid(id)) else {
                        continue;
                    };
                    let now = sp(b, id);
                    if now != last[i] {
                        seen[i].push((b.fixed_frame_cnt(), phase, now));
                    }
                    last[i] = now;
                }
            });
        }
        assert_eq!(b.fixed_frame_cnt(), 2486);
        assert_eq!(seen, [spot, bubble], "{word}");
    }
    assert_eq!(count, 318);
}

/// 55-a battle 3, UID 123: the melee of F907 is cut at F912 (#697451-458), the skill leaves SKILL
/// at F913 (#697560-562), the heal comes at F914 and its event, at F931, reaches the ability that
/// was cut too (#697577, #699082-083). Here the melee is that of 70-p54 at F588.
#[test]
fn a_skill_that_enters_its_state_cuts_a_running_attack() {
    let mut b = captured(Some((593, "2147483695")));
    run_to(&mut b, 592);
    let id = only(&b);
    fill(&mut b, id);
    b.unit_mut(id).hp = Fp::from(500);
    run_to(&mut b, 613);
    let expected = [
        "593 5 cast_end 14 MeleeAttack 1 4438133760 4438133760",
        "593 5 cast 14 ActiveBuffAbility 0 64424509440",
        "593 5 sp 14 171798691840 0",
        "593 5 unit_state 14 2 4",
        "593 7 buff_new 14 1 14 spot_s_1",
        "593 7 buff_on 14 1",
        "594 7 unit_state 14 4 1",
        "594 7 cast_end 14 ActiveBuffAbility 0 64281344000 64281344000",
        "595 3 cast 14 RangedHeal 14 10737418240",
        "595 3 unit_state 14 1 2",
        "612 9 anim_event 14 MeleeAttack",
        "612 9 anim_event 14 RangedHeal",
        "613 7 effect 14 RangedHeal 14",
    ];
    assert_eq!(rows(&b, 14, 589), expected);
}

#[test]
fn a_clip_without_an_end_animation_runs_on_through_a_skill() {
    for ends in [true, false] {
        let mut b = captured(Some((593, "2147483695")));
        run_to(&mut b, 592);
        let id = only(&b);
        fill(&mut b, id);
        let class = &mut b.part_mut(id, 0).class;
        let mut melee = class
            .concrete()
            .downcast_ref::<crate::parts::ability::attack::MeleeAttack>()
            .unwrap()
            .clone();
        melee.base.base.ends[0] = if ends { "Idle" } else { "" }.into();
        *class = Arc::new(melee);
        run_to(&mut b, 593);
        // SKILL plays nothing (2B74160), only IDLE after it does (2B713A8).
        assert_eq!(
            b.unit(id).playback.as_ref().is_some_and(|p| p.by.is_some()),
            !ends
        );
        run_to(&mut b, 594);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert!(play.by.is_none());
        assert!(Arc::ptr_eq(&play.clip, &b.unit(id).clips.0["Idle"]));
    }
}

fn start_channel(character: &str, level: i32, skill: i32) -> (BattleController, InstanceId) {
    let (data, prefabs) = &*DATA;
    let mut input = input(&[(character, 1, (2, 2), 1)]);
    let own = &mut input.squad[0];
    (own.phase, own.level, own.skill, own.skill_level) = (2, level, skill, 7);
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    run_to(&mut b, 60);
    let id = only(&b);
    fill(&mut b, id);
    assert!(b.use_skill(id));
    (b, id)
}

#[test]
fn withdrawing_during_a_channel_cancels_the_pending_end_clip() {
    let (mut b, id) = start_channel("char_401_elysm", 80, 1);
    advance_until(&mut b, |b| {
        b.unit(id)
            .playback
            .as_ref()
            .is_some_and(|p| p.spine_name() == "Skill_2_Loop")
    });
    assert!(b.withdraw(id, false, false, true));
    run_to(&mut b, 600);
    assert!(b.operators().next().is_none());
}

#[test]
fn a_channel_plays_each_clip_at_its_own_rate_not_the_ability_average() {
    let (mut b, id) = start_channel("char_017_huang", 90, 2);
    for key in ["Skill_2_Begin", "Skill_2_Loop", "Skill_2_Loop_End"] {
        advance_until(&mut b, |b| {
            b.unit(id)
                .playback
                .as_ref()
                .is_some_and(|p| p.spine_name() == key)
        });
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(play.speed, play.clip.speed, "{key}");
        assert_eq!(b.ability(&b.main_skill(id)).speed, 1.375);
    }
}

/// 303B6A8: the buffs of a stopped skill are only marked (274E864). `wisdel_s_3` gives the mode back when the list is
/// looked at next (30-p50 battle 1, F2287 and F2288).
#[test]
fn the_mode_of_a_stopped_skill_lasts_until_its_buffs_are_looked_at() {
    let (data, prefabs) = &*DATA;
    let mut input = input(&[("char_1035_wisdel", 1, (1, 2), 1)]);
    let own = &mut input.squad[0];
    (own.phase, own.level, own.skill, own.skill_level) = (2, 90, 2, 10);
    own.card = 0x8000_0001;
    input.operations[0].card = own.card;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    run_to(&mut b, 60);
    let id = only(&b);
    fill(&mut b, id);
    assert!(b.use_skill(id));
    // The buff comes with the event of its animation.
    run_to(&mut b, 100);
    let on = b.unit(id).mode;
    assert_ne!(on, 0);
    b.stop_affect(&b.main_skill(id));
    assert!(!b.skill_affecting(id));
    assert_eq!(b.unit(id).mode, on);
    run_to(&mut b, 101);
    assert_eq!(b.unit(id).mode, 0);
}

#[test]
fn a_stunned_operator_casts_as_soon_as_the_flag_is_gone() {
    let (mut b, id) = charged(SPOT, &[(50, 2)]);
    let uid = b.instance_uid(id);
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    b.add_buff(id, None, stun).unwrap();
    // The flag ends in the update of F71, in which the state is still STUN (2B74DE8).
    run_to(&mut b, 70);
    assert_eq!(sp(&b, id), 40 << 32);
    run_to(&mut b, 72);
    let expected = [
        format!("41 3 unit_state {uid} 1 5"),
        format!("71 3 buff_off {uid} 1"),
        format!("71 5 cast {uid} ActiveBuffAbility 0 {LIFETIME}"),
        format!("71 5 sp {uid} 171798691840 0"),
        format!("71 5 unit_state {uid} 5 4"),
        format!("71 7 buff_new {uid} 2 {uid} spot_s_1"),
        format!("71 7 buff_on {uid} 2"),
        format!("72 7 unit_state {uid} 4 1"),
        format!("72 7 cast_end {uid} ActiveBuffAbility 0 {NEXT} {NEXT}"),
    ];
    assert_eq!(rows(&b, uid, 41), expected);
}

/// Static evidence only: 2B743B0-2B74538, 2A57640 and `_stopAffectOnInterrupt` 0.
#[test]
fn a_stun_in_the_skill_state_cuts_the_cast_and_not_the_effect() {
    let (mut b, id) = charged(SPOT, &[(50, 2)]);
    let uid = b.instance_uid(id);
    run_to(&mut b, 50);
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    b.add_buff(id, None, stun).unwrap();
    run_to(&mut b, 531);
    let expected = [
        format!("50 5 cast {uid} ActiveBuffAbility 0 {LIFETIME}"),
        format!("50 5 sp {uid} 171798691840 0"),
        format!("50 5 unit_state {uid} 1 4"),
        format!("50 7 buff_new {uid} 1 {uid} spot_s_1"),
        format!("50 7 buff_on {uid} 1"),
        format!("50 9 buff_new {uid} 2 0 stun"),
        format!("50 9 buff_on {uid} 2"),
        format!("51 3 cast_end {uid} ActiveBuffAbility 1 {LIFETIME} {LIFETIME}"),
        format!("51 3 unit_state {uid} 4 1"),
        format!("52 3 unit_state {uid} 1 5"),
        format!("81 3 buff_off {uid} 2"),
        format!("82 3 unit_state {uid} 5 1"),
        format!("501 3 buff_off {uid} 1"),
    ];
    let seen = rows(&b, uid, 50);
    // The call between two ticks has no phase of its own.
    let seen: Vec<_> = seen.iter().map(|r| r.replace("50 - ", "50 9 ")).collect();
    assert_eq!(seen, expected);
    assert_eq!(sp(&b, id), 1 << 32);
}

#[test]
fn a_withdrawal_or_a_death_leaves_nothing_of_the_skill() {
    // 5 s into the skill, and the card is ready again after 1 s.
    let ops = [(50, 2), (200, 1), (240, 0)];
    let mut b = alone(SPOT, &ops, |run| {
        run.squad[0].panel.set(Attribute::RespawnTime, Fp::from(1));
    });
    run_to(&mut b, 49);
    let id = only(&b);
    fill(&mut b, id);
    let uid = b.instance_uid(id);
    let mut dead = b.clone();
    run_to(&mut b, 199);
    assert_eq!((b.unit(id).mode, sp(&b, id)), (1, 0));
    run_to(&mut b, 240);
    let left = [
        format!("200 5 unit_state {uid} 1 -1"),
        format!("200 5 buff_off {uid} 1"),
        format!("200 5 log 3 {uid} 4"),
    ];
    assert_eq!(rows(&b, uid, 200), left);
    assert_eq!(writes(&b, uid, 200), []);
    let next = only(&b);
    assert_ne!(b.instance_uid(next), uid);
    assert_eq!((b.unit(next).mode, sp(&b, next)), (0, 15 << 32));
    assert_eq!(b.unit(next).buffs.iter().count(), 0);
    // Its timer starts anew as well.
    run_to(&mut b, 269);
    assert_eq!(sp(&b, next), 15 << 32);
    run_to(&mut b, 270);
    assert_eq!(sp(&b, next), 16 << 32);

    run_to(&mut dead, 199);
    let hp = dead.unit(id).hp.raw_value();
    struck(
        &mut dead,
        None,
        id,
        Fp::from(1_000_000),
        DamageType::Physical,
    );
    let count = dead.units().count();
    run_to(&mut dead, 229);
    let left = [
        format!("199 - unit_state {uid} 1 6"),
        format!("199 - unit_state {uid} 6 -1"),
        format!("199 - buff_off {uid} 1"),
        format!("199 - log 3 {uid} 2"),
    ];
    assert_eq!(rows(&dead, uid, 199), left);
    assert_eq!(writes(&dead, uid, 199), [(199, hp, 0)]);
    // It lies there with its SP as it was until the recycle.
    assert_eq!(dead.units().count(), count - 1);
}

/// Static evidence only: 2B74540 while the operator is in SKILL, 2A511D4 while it is not.
#[test]
fn a_cast_ends_with_its_operator_before_the_buff_comes() {
    let ops = [(50, 2), (50, 1)];
    for (character, sp, order) in [
        (
            SPOT,
            40_i64,
            &["unit_state", "cast_end", "unit_state", "log"][..],
        ),
        (BUBBLE, 45, &["unit_state", "cast_end", "log"]),
    ] {
        let (mut b, id) = charged(character, &ops);
        let uid = b.instance_uid(id);
        run_to(&mut b, 60);
        let seen = rows(&b, uid, 50);
        let kinds: Vec<_> = seen.iter().map(|r| r.split(' ').nth(2).unwrap()).collect();
        assert_eq!(kinds[0], "cast");
        assert_eq!(seen[1], format!("50 5 sp {uid} {} 0", sp << 32));
        assert_eq!(kinds[2..], *order);
        assert_eq!(*seen.last().unwrap(), format!("50 5 log 3 {uid} 4"));
        assert!(
            seen.iter()
                .any(|r| r.contains(&format!("cast_end {uid} ActiveBuffAbility 1 ")))
        );
    }
}

#[test]
fn a_foreign_buff_outlives_the_skill() {
    let (mut b, id) = charged(SPOT, &[(50, 2)]);
    let base = b.unit(id).atk();
    run_to(&mut b, 60);
    let aura = buff("aura", &[(Attribute::Atk, Op::Addition, 5.)]);
    let held = b.add_buff(id, Some(id), aura).unwrap().unwrap();
    run_to(&mut b, 500);
    assert_eq!(b.unit(id).mode, 1);
    run_to(&mut b, 501);
    assert_eq!(b.unit(id).mode, 0);
    assert_eq!(b.unit(id).atk(), base + Fp::from(5));
    assert!(b.remove_buff(held));
    assert_eq!(b.unit(id).atk(), base);
}

/// 93-p56b battle 2, seq 896380-896417: Cardigan pays in the operation, and the share of her maximum
/// comes a wait of zero later. A stun leaves the cast alone, since it does not hold her in SKILL
/// (`_switchToState` 0) and is not her attack, which the exit of ATTACK ends (2B73D54-5C).
#[test]
fn a_heal_of_oneself_follows_the_payment_at_once_and_lasts_a_period() {
    for stunned in [false, true] {
        let (mut b, id) = charged(CARDIGAN, &[(50, 2)]);
        let uid = b.instance_uid(id);
        let full = b.unit(id).max_hp();
        let missing = Fp::from(100);
        b.unit_mut(id).hp = full - missing;
        run_to(&mut b, 50);
        let heal = events(&b).find_map(|e| match *e {
            Event::Modify {
                target_type: 0,
                amount,
                real,
                ..
            } => Some((amount, real)),
            _ => None,
        });
        let share = full * Fp::from_float(0.2);
        assert_eq!(heal, Some((share.raw_value(), missing.raw_value())));
        assert_eq!(sp(&b, id), 0);
        if stunned {
            b.add_buff(id, None, stunning()).unwrap();
        }
        run_to(&mut b, 100);
        let mut seen = rows(&b, uid, 50);
        seen.retain(|row| !row.contains("buff_") && !row.contains("unit_state"));
        let expected = [
            // 1.2 s.
            format!("50 5 cast {uid} Heal 0 5153960960"),
            format!("50 5 sp {uid} 111669149696 0"),
            format!("50 7 effect {uid} Heal {uid}"),
            format!("86 7 cast_end {uid} Heal 0 5120 0"),
        ];
        assert_eq!(seen, expected);
    }
}

/// Its operator ends the cast when it goes. One that ends in the operation of the next frame has
/// healed already.
#[test]
fn a_heal_of_oneself_ends_with_its_operator() {
    let (mut b, id) = charged(CARDIGAN, &[(50, 2), (51, 1)]);
    let uid = b.instance_uid(id);
    run_to(&mut b, 100);
    let seen = rows(&b, uid, 50);
    let ends = |row: &&String| row.contains("cast_end");
    let end = format!("51 5 cast_end {uid} Heal 1 ");
    assert!(seen.iter().filter(ends).all(|row| row.starts_with(&end)));
    assert_eq!(seen.iter().filter(ends).count(), 1, "{seen:?}");
}

/// The SP is no reason to refuse here, only the effect.
#[test]
fn a_skill_that_still_runs_is_not_cast_again() {
    let mut b = alone(SPOT, &[(50, 2), (51, 2)], |run| {
        let skill = run.squad[0].skill.as_mut().unwrap();
        (skill.config.cost, skill.config.initial) = (1, 1);
        skill.config.recovers_during_effect = true;
    });
    run_to(&mut b, 49);
    let id = only(&b);
    let uid = b.instance_uid(id);
    run_to(&mut b, 500);
    assert_eq!(sp(&b, id), 1 << 32);
    run_to(&mut b, 501);
    let casts = rows(&b, uid, 40);
    let casts = casts.iter().filter(|r| r.contains(" sp "));
    let row = |frame| format!("{frame} 5 sp {uid} {} 0", 1_i64 << 32);
    assert_eq!(casts.collect::<Vec<_>>(), [&row(50), &row(501)]);
}

/// Bubble's skill has `_switchToState` 0 (2A630A0-2A63104). 57-refs #2543 has the bits of its DEF, and
/// 80-p55 battle 2 the same rows at F1870 (#942383-942513, #944327).
#[test]
fn a_skill_without_its_state_leaves_a_running_attack_alone() {
    let mut control = captured(None);
    let bubble = |b: &BattleController| b.operators().nth(1).map(|(id, _)| id);
    advance_until(&mut control, |b| {
        b.fixed_frame_cnt() > 2060 && bubble(b).is_some_and(|id| b.part(id, 0).cast.active)
    });
    let id = bubble(&control).unwrap();
    let base = control.unit(id).get(Attribute::Def).raw_value();
    let cast = control.fixed_frame_cnt() + 1;
    let mut b = captured(Some((cast, "2147483784")));
    for battle in [&mut control, &mut b] {
        run_to(battle, cast + 36);
    }
    assert_eq!(sp(&b, id), 0);
    let raised = Fp::from_raw(base) * (Fp::from(1) + Fp::from_float(f32::from_bits(1_045_220_557)));
    assert_eq!(
        b.unit(id).get(Attribute::Def).raw_value(),
        raised.raw_value()
    );
    let extra = [
        // 35 s, and later one tick less.
        format!("{cast} 5 cast 19 ActiveBuffAbility 0 150323855360"),
        format!("{cast} 5 sp 19 193273528320 0"),
        format!("{cast} 7 buff_new 19 1 19 multi_def"),
        format!("{cast} 7 buff_on 19 1"),
        format!(
            "{} 7 cast_end 19 ActiveBuffAbility 0 150180689920 150180689920",
            cast + 1
        ),
    ];
    let expected = rows(&control, 19, cast);
    let kinds = ["effect 19 MeleeAttack", "cast_end 19 MeleeAttack 0"];
    assert!(
        kinds
            .iter()
            .all(|kind| expected.iter().any(|r| r.contains(kind)))
    );
    let (added, kept): (Vec<_>, Vec<_>) = rows(&b, 19, cast)
        .into_iter()
        .partition(|r| extra.contains(r));
    assert_eq!(added, extra);
    assert_eq!(kept, expected);
}

/// The buff takes its mode with it, but the ability counts on (303B484, `_checkBuffEarlyFinish` 0).
#[test]
fn a_removed_buff_gives_the_mode_back_and_the_skill_still_counts() {
    let (mut b, id) = charged(SPOT, &[(50, 2)]);
    let panel = |b: &BattleController| {
        let own = |row: &AttributeRow| b.unit(id).get(row.attribute);
        ATTRIBUTES.iter().map(own).collect::<Vec<_>>()
    };
    let base = panel(&b);
    run_to(&mut b, 100);
    assert!(b.remove_buff_by_key(id, "spot_s_1"));
    assert_eq!((b.unit(id).mode, panel(&b)), (1, base));
    run_to(&mut b, 101);
    assert_eq!(b.unit(id).mode, 0);
    // 451 ticks, and a second.
    run_to(&mut b, 530);
    assert_eq!(sp(&b, id), 0);
    run_to(&mut b, 531);
    assert_eq!(sp(&b, id), 1 << 32);
}

/// Static evidence only: 2B736E8 and 268E4A4-CC.
#[test]
fn an_attack_that_finds_its_mode_gone_does_nothing() {
    let healing = || {
        let (mut b, id) = charged(SPOT, &[(50, 2)]);
        b.unit_mut(id).hp = Fp::from(500);
        run_to(&mut b, 51);
        (b.instance_uid(id), b, id)
    };
    // Before the first heal starts: ATTACK without a cast, until the next poll.
    let (uid, mut b, id) = healing();
    assert!(b.remove_buff_by_key(id, "spot_s_1"));
    run_to(&mut b, 80);
    let expected = [
        format!("52 3 unit_state {uid} 1 2"),
        format!("53 3 unit_state {uid} 2 1"),
    ];
    assert_eq!(rows(&b, uid, 52), expected);
    // Between the update and the spell of F70: detached, the cast has no effect and no end.
    let (uid, mut b, id) = healing();
    run_to(&mut b, 69);
    b.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::PhysicsAndDialog) {
            assert!(b.remove_buff_by_key(id, "spot_s_1"));
        }
    });
    run_to(&mut b, 100);
    let expected = [
        format!("69 9 anim_event {uid} RangedHeal"),
        format!("70 6 buff_off {uid} 1"),
        format!("71 3 unit_state {uid} 2 1"),
    ];
    assert_eq!(rows(&b, uid, 53), expected);
    assert!(b.unit(id).hp == Fp::from(500));
}

/// `_canSwitchDuringBorn` is 1 (2A63114-4C) and the exit of BORN locates too (2B71248): static evidence
/// only, no exported skill starts full.
#[test]
fn an_operator_casts_in_the_frame_of_its_deployment() {
    let mut b = alone(SPOT, &[(1, 2)], |run| {
        let skill = run.squad[0].skill.as_mut().unwrap();
        skill.config.initial = skill.config.cost;
    });
    let id = only(&b);
    let uid = b.instance_uid(id);
    assert!(b.unit(id).located);
    run_to(&mut b, 3);
    let expected = [
        format!("1 5 unit_state {uid} -1 7"),
        format!("1 5 cast {uid} ActiveBuffAbility 0 {LIFETIME}"),
        format!("1 5 sp {uid} 171798691840 0"),
        format!("1 5 unit_state {uid} 7 4"),
        format!("1 7 buff_new {uid} 1 {uid} spot_s_1"),
        format!("1 7 buff_on {uid} 1"),
        format!("2 7 unit_state {uid} 4 1"),
        format!("2 7 cast_end {uid} ActiveBuffAbility 0 {NEXT} {NEXT}"),
    ];
    assert_eq!(rows(&b, uid, 1), expected);
    advance_until(&mut b, |b| b.unit(id).mode == 0);
    assert_eq!(b.fixed_frame_cnt(), 1 + 451);
}

/// The timers are two: 25 s from 15 to 40 SP, as from F180 to F931 in the captures.
#[test]
fn sp_come_while_the_cost_is_full() {
    let mut b = alone(SPOT, &[], |run| (run.initial, run.cap) = (20, 20));
    let id = only(&b);
    run_to(&mut b, 500);
    for (frame, expected) in [(751, 39), (752, 40), (900, 40)] {
        run_to(&mut b, frame);
        let cost = b.game().unwrap().cost();
        assert_eq!((cost, sp(&b, id)), (20, expected << 32), "F{frame}");
    }
}

/// The range of the skill is that of mode 1 alone, 3x3 (`x-4`).
#[test]
fn an_ally_on_the_diagonal_is_healed_only_while_the_skill_lasts() {
    let mut input = input(&[(SPOT, 1, (2, 2), 1), (BUBBLE, 4, (3, 3), 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
    let cast = Operation {
        stamp: 5f32.to_bits(),
        op: 2,
        ..input.operations[0]
    };
    input.operations.push(cast);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    run_to(&mut b, 31);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    fill(&mut b, ids[0]);
    while b.fixed_frame_cnt() < 800 {
        b.unit_mut(ids[1]).hp = Fp::from(500);
        b.on_tick(|_, _| {});
    }
    let [spot, bubble] = [0, 1].map(|i| b.instance_uid(ids[i]));
    let heals = b.trace().unwrap().iter().filter_map(|r| match r.event {
        // The skill itself has no target.
        Event::Cast { uid, target, .. } if target != 0 => Some((r.frame, uid, target)),
        _ => None,
    });
    // The first two frames after the skill (71-p54c battle 0) and every 76 (55-a battle 3); the
    // seventh would come after the 451 of the skill.
    let expected = (0..6).map(|i| (152 + 76 * i, spot, bubble));
    assert_eq!(heals.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
}

/// Static evidence only: 2B64B54-C8 and 275DE8C. The heal of F52 goes with its mode before DEAD could
/// interrupt it.
#[test]
fn a_death_finishes_an_ended_buff_before_the_state_machine_stops() {
    let (mut b, id) = charged(SPOT, &[(50, 2)]);
    let uid = b.instance_uid(id);
    run_to(&mut b, 51);
    // Its share of the maximum is less than the tolerance once the maximum is its own again.
    let more = buff("more", &[(Attribute::MaxHp, Op::Addition, 2e8)]);
    let more = b.add_buff(id, None, more).unwrap().unwrap();
    b.unit_mut(id).hp = Fp::from(1);
    run_to(&mut b, 52);
    assert!(b.part(id, 1).cast.active);
    assert!(b.remove_buff_by_key(id, "spot_s_1"));
    assert!(b.remove_buff(more) && b.operators().count() == 0);
    let expected = [
        format!("52 3 cast {uid} RangedHeal {uid} 10737418240"),
        format!("52 3 unit_state {uid} 1 2"),
        format!("52 - buff_off {uid} 1"),
        format!("52 - buff_off {uid} 2"),
        format!("52 - unit_state {uid} 2 6"),
        format!("52 - unit_state {uid} 6 -1"),
        // Clear finds the other one before its mark (2741AA4-AAC), and ends it as well.
        format!("52 - buff_off {uid} 2"),
        format!("52 - log 3 {uid} 2"),
    ];
    assert_eq!(rows(&b, uid, 52), expected);
    assert_eq!(writes(&b, uid, 52), [(52, 1 << 32, 0)]);
    assert_eq!(b.unit(id).mode, 0);
}

fn unit(b: &BattleController, uid: u32) -> InstanceId {
    let mut units = b.units().map(|(id, _)| id);
    units.find(|&id| b.instance_uid(id) == uid).unwrap()
}

/// 80-p55 battle 2 after `frame`.
pub(super) fn replaced(frame: u32) -> BattleController {
    let mut b = captured_battle(581, REPLACED);
    run_to(&mut b, frame);
    b
}

/// The keys of what `uid` launches from `frame` on.
fn launches(b: &BattleController, uid: u32, frame: u32) -> Vec<(u32, &str)> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let launch = |r: &'_ crate::trace::Record| match &r.event {
        Event::Launch { source, .. } if *source == uid => Some(r.frame),
        _ => None,
    };
    let key = |event: &'_ Event| match event {
        Event::Launch { key, .. } => key.starts_with("projectile_stward_s1"),
        _ => false,
    };
    let word = |own| if own { "skill" } else { "attack" };
    records
        .filter_map(|r| Some((launch(r)?, word(key(&r.event)))))
        .collect()
}

/// The timers of the SP, the cost and the cards stand still in a frame of an inactive player (29D63F4,
/// 26D94EC, 26D9560). What an event or an operation changes still changes. Static evidence only: no
/// capture has one.
#[test]
fn an_inactive_player_gets_neither_cost_nor_sp() {
    let mut input = input(&[(SPOT, 150, (2, 2), 1), ("char_503_rang", 361, (1, 2), 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
    let (data, prefabs) = &*DATA;
    let mut b = start(Run::load(data, "main_00-01", prefabs, &input).unwrap());
    // Another side has no part in it.
    b.mark_player_active(PlayerSide::SideA, false);
    run_to(&mut b, 179);
    let id = only(&b);
    let seen = |b: &BattleController| {
        let deployed = b.operators().count();
        (b.game().unwrap().cost(), sp(b, id) >> 32, deployed)
    };
    b.mark_player_active(PlayerSide::Default, false);
    run_to(&mut b, 180);
    assert_eq!(seen(&b), (0, 15, 1));
    b.mark_player_active(PlayerSide::Default, true);
    for (frame, expected) in [(181, (1, 16, 1)), (361, (6, 22, 1)), (362, (0, 22, 2))] {
        run_to(&mut b, frame);
        assert_eq!(seen(&b), expected, "F{frame}");
    }
}

/// `settled55`, `time55` and the payments of 80-p55 battle 2: every change of the SP of the three
/// from one phase to the next, so without the 30 that Croissant has just before she pays (1009487,
/// 1172651). A gain is at the launch of an attack (seq 881293-881297) or at a hit (969262-969266),
/// never while the skill casts (904189-904191, 989201-989203), nor for a hit in the frame of the
/// payment (1056145-1056219) or for the attack of F1032, whose target was gone (871820).
#[test]
fn sp_follow_the_captured_launches_and_hits() {
    let steward: &[&[(u32, i32)]] = &[
        &[(1274, 7), (1323, 7), (1372, 7), (1421, 7), (1470, 7)],
        &[
            (1503, 3),
            (1568, 7),
            (1633, 7),
            (1682, 7),
            (1731, 7),
            (1780, 7),
        ],
        &[
            (1813, 3),
            (1878, 7),
            (1927, 7),
            (1976, 7),
            (2025, 7),
            (2074, 7),
        ],
        &[
            (2107, 3),
            (2172, 7),
            (2221, 7),
            (2270, 7),
            (2319, 7),
            (2384, 7),
        ],
    ];
    let hung: &[&[(u32, i32)]] = &[
        &[
            (2085, 7),
            (2131, 7),
            (2146, 7),
            (2183, 7),
            (2207, 7),
            (2235, 7),
        ],
        &[
            (2236, 3),
            (2287, 7),
            (2329, 7),
            (2339, 7),
            (2390, 7),
            (2391, 7),
            (2443, 7),
        ],
        &[
            (2444, 3),
            (2495, 7),
            (2527, 7),
            (2547, 7),
            (2549, 3),
            (2579, 7),
            (2599, 7),
        ],
        &[
            (2601, 3),
            (2651, 7),
            (2683, 7),
            (2709, 3),
            (2735, 7),
            (2787, 7),
            (2791, 3),
        ],
        &[
            (2794, 3),
            (2873, 3),
            (2891, 7),
            (2955, 3),
            (3037, 3),
            (3066, 7),
            (3118, 7),
        ],
        &[
            (3119, 3),
            (3201, 3),
            (3222, 7),
            (3274, 7),
            (3283, 3),
            (3326, 7),
            (3365, 3),
        ],
        &[
            (3366, 3),
            (3430, 7),
            (3432, 7),
            (3482, 7),
            (3484, 7),
            (3534, 7),
            (3536, 7),
        ],
        &[
            (3538, 3),
            (3586, 7),
            (3588, 7),
            (3638, 7),
            (3640, 7),
            (3692, 7),
            (3700, 7),
        ],
        &[
            (3701, 3),
            (3744, 7),
            (3791, 7),
            (3796, 7),
            (3848, 7),
            (3882, 7),
            (3900, 7),
        ],
        &[
            (3903, 3),
            (3952, 7),
            (3973, 7),
            (3978, 7),
            (3998, 3),
            (4030, 7),
            (4064, 7),
        ],
        &[(4066, 3), (4134, 7), (4155, 7)],
    ];
    // The first round starts at 0 with a gain, each other one with the payment.
    let changes = |rounds: &[&[(u32, i32)]]| {
        let rounds = rounds.iter().enumerate();
        let round = |(i, round): (usize, &&[(u32, i32)])| {
            let from = i64::from(i == 0);
            let sp = (from..).zip(round.to_vec());
            sp.map(|(sp, (frame, phase))| (frame, phase, sp << 32))
                .collect::<Vec<_>>()
        };
        rounds.flat_map(round).collect::<Vec<_>>()
    };
    let times =
        |first: u32, to: i64| (1..=to).map(move |sp| (first + 30 * (sp as u32 - 1), 3, sp << 32));
    // From F1600 the eleventh point comes a frame late, and with the thirtieth the cast.
    let mut croissant: Vec<_> = times(1600, 10).collect();
    croissant.extend(times(1601, 29).skip(10));
    croissant.push((2471, 3, 0));
    croissant.extend(times(3102, 29));
    croissant.push((3972, 3, 0));
    croissant.extend(times(4603, 10));

    let mut b = captured_battle(581, REPLACED);
    let mut seen: [Vec<(u32, i32, i64)>; 3] = Default::default();
    let mut last = [0; 3];
    while b.game().unwrap().result().is_none() {
        b.on_tick(|b, event| {
            let phase = match event {
                TickEvent::Phase(Phase::BattleSystems) => 3,
                TickEvent::Phase(Phase::PhysicsAndDialog) => 5,
                TickEvent::Phase(Phase::GlobalBuffAndEnv) => 7,
                _ => return,
            };
            let ids: Vec<_> = b.units().map(|(id, _)| id).collect();
            for id in ids {
                let uid = b.instance_uid(id);
                let Some(i) = [607, 633, 667].iter().position(|&own| own == uid) else {
                    continue;
                };
                let now = sp(b, id);
                if now != last[i] {
                    seen[i].push((b.fixed_frame_cnt(), phase, now));
                }
                last[i] = now;
            }
        });
    }
    assert_eq!(b.fixed_frame_cnt(), 5133);
    let expected = [changes(steward), croissant, changes(hung)];
    assert_eq!(seen, expected);
}

/// Static evidence only: 2A704C4 refunds for reason 3 alone.
#[test]
fn a_replaced_attack_that_is_cut_is_lost_and_the_next_one_is_plain() {
    let steward = 607;
    // Cast at F1503, launched at F1519 (#902342, #904188).
    let mut cut = replaced(1504);
    let id = unit(&cut, steward);
    let [own, skill] = [0, cut.unit(id).parts.len() - 1];
    assert!(cut.part(id, skill).cast.active);
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    cut.add_buff(id, None, stun).unwrap();
    run_to(&mut cut, 1505);
    // It has counted down once since the cast; the attack takes over the rest.
    let left = 6_871_947_776 - 143_165_440_i64;
    let expected = [
        format!("1505 3 cast_end {steward} RangedAttack 1 {left} 0"),
        format!("1505 3 unit_state {steward} 2 5"),
    ];
    assert_eq!(rows(&cut, steward, 1505), expected);
    assert!(cut.unit(id).replacement.is_none());
    assert_eq!(
        cut.part(id, own).cooldown.remaining.raw_value(),
        left - 143_165_440
    );
    assert_eq!(sp(&cut, id), 0);
    // The rest of the clip has gone with it. The next attack is his own and gives a point.
    advance_until(&mut cut, |b| !launches(b, steward, 1504).is_empty());
    assert_eq!(launches(&cut, steward, 1504)[0].1, "attack");
    assert_eq!(sp(&cut, id), 1 << 32);

    // One that has been launched hits all the same: F1829, and F1833 for 1.5 times the attack
    // (#937758, #938250). It gives no point.
    let mut late = replaced(1829);
    assert_eq!(launches(&late, steward, 1829), [(1829, "skill")]);
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    late.add_buff(id, None, stun).unwrap();
    run_to(&mut late, 1833);
    let hits = events(&late).filter(|e| {
        matches!(e, Event::Modify { target_type: 0, source, amount, .. }
            if *source == steward && *amount == 1_604_170_249_200)
    });
    assert_eq!(hits.count(), 1);
    assert_eq!(sp(&late, id), 0);
}

/// Static evidence only: 2A511D4 and the interruption of the state machine.
#[test]
fn nothing_of_a_replaced_attack_outlives_its_operator() {
    for reason in [Reason::HpZero, Reason::Withdraw] {
        let mut b = replaced(1504);
        let id = unit(&b, 607);
        let paid = sp(&b, id);
        if let Reason::HpZero = reason {
            struck(&mut b, None, id, Fp::from(1_000_000), DamageType::Physical);
        } else {
            b.finish_me(id, reason);
        }
        run_to(&mut b, 1600);
        assert_eq!(paid, 0);
        let ends = rows(&b, 607, 1504);
        let ends = ends.iter().filter(|r| r.contains("cast_end"));
        assert_eq!(ends.count(), 1);
        assert_eq!(launches(&b, 607, 1504), []);
    }
}

/// Static evidence only: 2A704C4-2A705EC and 2B671B0. With the SP back, the end of the cast finds the
/// next target, and its attack is replaced as well.
#[test]
fn a_target_that_dies_before_the_launch_gives_the_sp_back() {
    let mut b = replaced(1504);
    let id = unit(&b, 607);
    let target = unit(&b, 614);
    struck(&mut b, None, target, Fp::from(1_000_000), DamageType::Arts);
    let mut alone = b.clone();
    run_to(&mut b, 1518);
    assert_eq!(sp(&b, id), 0);
    run_to(&mut b, 1519);
    // What a plain attack had left when it lost its target after as many updates (#871820).
    let left = 4_581_300_736_i64;
    let again = [
        format!("1519 7 sp 607 {} 0", 5_i64 << 32),
        "1519 7 cast 607 RangedAttack 616 6871947776".into(),
        // It reads the timer when all this is over.
        format!("1519 7 cast_end 607 RangedAttack 3 {left} 6871947776"),
    ];
    assert_eq!(rows(&b, 607, 1519), again);
    assert_eq!(launches(&b, 607, 1504), []);

    // Without another target it keeps them for the next attack.
    let trigger = alone.unit(id).triggers[0].clone();
    alone.trigger_mut(&trigger).ticker.next = 1550;
    run_to(&mut alone, 1519);
    assert_eq!(sp(&alone, id), 5 << 32);
    assert!(alone.unit(id).replacement.is_none());
    assert!(alone.ready(&alone.unit(id).parts[0]));
    let lost = [
        format!("1519 7 cast_end 607 RangedAttack 3 {left} 0"),
        "1519 7 unit_state 607 2 1".into(),
    ];
    let mut seen = rows(&alone, 607, 1519);
    seen.sort_unstable();
    assert_eq!(seen, lost);
    run_to(&mut alone, 1552);
    let paid = rows(&alone, 607, 1520);
    let paid: Vec<_> = paid.iter().filter(|r| r.contains(" sp ")).collect();
    assert_eq!(paid, [&format!("1550 3 sp 607 {} 0", 5_i64 << 32)]);
}

/// Static evidence only for all but the plain hits: 27C6354-27C6360 behind 29CEE7C, 27C4670-94.
#[test]
fn only_a_hit_that_counts_gives_sp() {
    let hit = |damage, atk: i32, flag: Option<Flag>| {
        let mut b = alone(HUNG, &[], |_| {});
        run_to(&mut b, 40);
        let id = only(&b);
        b.unit_mut(id).hp = Fp::from(500);
        if let Some(flag) = flag {
            b.add_buff(id, None, flagged("shield", flag)).unwrap();
        }
        struck(&mut b, None, id, Fp::from(atk), damage);
        sp(&b, id) >> 32
    };
    assert_eq!(hit(DamageType::Physical, 300, None), 1);
    assert_eq!(hit(DamageType::Arts, 300, None), 1);
    // The last one counts as well (80-p55 battle 2, #1186781-1186788).
    assert_eq!(hit(DamageType::Physical, 1_000_000, None), 1);
    assert_eq!(hit(DamageType::Physical, 300, Some(Flag::Invincible)), 0);
    assert_eq!(hit(DamageType::Physical, 0, None), 0);
    assert_eq!(hit(DamageType::Heal, 300, None), 0);
}

/// Steward gets a point at each launch, here without those to pay with, and Hung one at a hit. Both
/// come through 27C6484, which asks for the flag. What a lost cast gives back does not (27C270C).
#[test]
fn stopped_sp_come_by_no_attack_and_no_hit_but_back_from_a_lost_cast() {
    let stopping = || flagged("stop", Flag::SpRecoverStopped);
    for (stopped, points) in [(false, 1), (true, 0)] {
        let mut b = replaced(1502);
        let id = unit(&b, 607);
        b.unit_mut(id).sp.set(Fp::from(0));
        if stopped {
            b.add_buff(id, None, stopping()).unwrap();
        }
        run_to(&mut b, 1568);
        assert_eq!(launches(&b, 607, 1502).len(), 2);
        assert_eq!(sp(&b, id) >> 32, 2 * points);

        let mut b = alone(HUNG, &[], |_| {});
        run_to(&mut b, 40);
        let id = only(&b);
        if stopped {
            b.add_buff(id, None, stopping()).unwrap();
        }
        struck(&mut b, None, id, Fp::from(300), DamageType::Physical);
        assert_eq!(sp(&b, id) >> 32, points);
    }
    for (flag, again) in [
        (Flag::SpRecoverStopped, true),
        (Flag::SpModifyStopped, false),
    ] {
        let mut b = replaced(1504);
        let id = unit(&b, 607);
        b.add_buff(id, None, flagged("stop", flag)).unwrap();
        let target = unit(&b, 614);
        struck(&mut b, None, target, Fp::from(1_000_000), DamageType::Arts);
        run_to(&mut b, 1518);
        assert_eq!(sp(&b, id), 0);
        run_to(&mut b, 1519);
        // Paid for at once, unless nothing can be.
        let paid = format!("1519 7 sp 607 {} 0", 5_i64 << 32);
        assert_eq!(rows(&b, 607, 1519).contains(&paid), again);
        assert_eq!(sp(&b, id), if again { 0 } else { 5 << 32 });
    }
}

/// Hung with an increment that is no whole point, which no exported row has.
#[test]
fn a_hit_gives_the_increment_of_the_row() {
    let mut b = alone(HUNG, &[], |run| {
        let skill = run.squad[0].skill.as_mut().unwrap();
        skill.config.increments[2] = Fp::from_float(1.5);
    });
    run_to(&mut b, 40);
    let id = only(&b);
    for total in [6_442_450_944, 12_884_901_888, 19_327_352_832, 6 << 32] {
        struck(&mut b, None, id, Fp::from(300), DamageType::Physical);
        assert_eq!(sp(&b, id), total);
    }
}

/// OnCastSucceed 2A5271C sets the flag, once DoCast has paid and registered the replacement (2A4EECC,
/// 2A4EEF4). An ability that cannot be registered stops the engine in between.
#[test]
fn the_payment_comes_before_the_registration_and_the_stop_after_it() {
    let mut b = replaced(1502);
    let id = unit(&b, 607);
    assert_eq!(sp(&b, id), 5 << 32);
    Arc::make_mut(&mut b.unit_mut(id).combat).strike = Some(ComponentKey(usize::MAX));
    let attack = AssertUnwindSafe(|| b.cast_skill(id, false));
    assert!(catch_unwind(attack).is_err());
    assert!(b.unit(id).replacement.is_none());
    assert_eq!(sp(&b, id), 0);
    b.gain_sp(id, SpSource::Attack);
    assert_eq!(sp(&b, id), 1 << 32);
}

#[test]
fn abnormal_skill_readiness_ignores_a_disabled_combat_slot() {
    use super::ability_component_tests::{animated, install, spec};
    let mut b = alone(HUNG, &[], |_| {});
    let id = only(&b);
    fill(&mut b, id);
    run_to(&mut b, 97);
    b.unit_mut(id).hp = Fp::from(500);
    let combat = install(&mut b, id, spec(animated()));
    b.unit_mut(id).modes[0].combat = Some(combat.clone());
    b.reset_cooldown(&combat, true);
    b.add_buff(id, None, flagged("allow", Flag::SkillActivableInAbnormal))
        .unwrap();
    b.add_buff(id, None, stunning()).unwrap();
    b.ensure_abnormal_skill(id);
    assert!(b.unit(id).stunned());
    b.add_buff(id, None, flagged("disable", Flag::DisableCombat))
        .unwrap();
    let trigger = b
        .skill_trigger(id)
        .or_else(|| b.attack_trigger(id))
        .unwrap();
    let frame = b.fixed_frame_cnt();
    b.trigger_mut(&trigger).ticker.next = frame + 1;
    b.ensure_abnormal_skill(id);
    assert!(b.unit(id).stunned());
    b.trigger_mut(&trigger).ticker.next = frame;
    b.ensure_abnormal_skill(id);
    assert!(!b.unit(id).stunned());
}

/// Hung alone since F1. His trigger searches in F2 and every third update from then on.
#[test]
fn a_charged_heal_waits_for_a_wounded_ally_and_pays_ahead() {
    let mut b = alone(HUNG, &[], |_| {});
    let id = only(&b);
    let uid = b.instance_uid(id);
    fill(&mut b, id);
    let full = b.unit(id).max_hp();
    for (wounded, paid) in [(97, 98), (98, 101), (99, 101), (100, 101)] {
        let mut b = b.clone();
        run_to(&mut b, wounded);
        // Static evidence only: with no one to heal it keeps the SP, and no hit adds to them.
        assert_eq!(sp(&b, id), 6 << 32);
        struck(&mut b, None, id, Fp::from(300), DamageType::Physical);
        assert_eq!(sp(&b, id), 6 << 32);
        let mut healed = b.clone();
        run_to(&mut b, paid + 3);
        let expected = [
            format!("{paid} 3 sp {uid} {} 0", 6_i64 << 32),
            // The state asks the same trigger, which is due again only now (#985591-986568).
            format!("{} 3 cast {uid} RangedHeal {uid} 5153960960", paid + 3),
            format!("{} 3 unit_state {uid} 1 2", paid + 3),
        ];
        assert_eq!(rows(&b, uid, wounded), expected, "F{wounded}");
        // If he is well again before the search, nothing happens.
        healed.unit_mut(id).hp = full;
        run_to(&mut healed, paid + 3);
        assert_eq!(rows(&healed, uid, wounded), [""; 0]);
    }

    // From the payment to the next update no hit counts (#1056145-1056219), after it the ability is
    // seen not to cast, and once it casts none does again (#985606-985712, #986583).
    run_to(&mut b, 100);
    b.unit_mut(id).hp = Fp::from(500);
    for (frame, gain) in [(101, 0), (102, 1), (103, 1), (104, 0)] {
        let mut b = b.clone();
        run_to(&mut b, frame);
        struck(&mut b, None, id, Fp::from(300), DamageType::Physical);
        assert_eq!(sp(&b, id), gain << 32, "F{frame}");
    }
}

/// Hung is about to attack at F2213 (#983062-983072), two updates before his trigger is due again.
#[test]
fn an_attack_that_starts_asks_the_trigger_of_the_skill_at_once() {
    let hung = 667;
    let mut b = replaced(2212);
    let id = unit(&b, hung);
    let trigger = b.unit(id).triggers.last().unwrap().clone();
    assert_eq!(b.trigger(&trigger).ticker.next, 2215);
    fill(&mut b, id);
    let mut well = b.clone();
    run_to(&mut b, 2213);
    // In 80-p55 battle 2 it was due both times (#1140087, #1180020): static evidence only.
    let expected = [
        format!("2213 3 sp {hung} {} 0", 6_i64 << 32),
        format!("2213 3 cast {hung} RangedHeal 595 5153960960"),
    ];
    let seen = rows(&b, hung, 2213);
    assert_eq!(seen, expected);
    // The forced search leaves the deadline alone: Next does nothing while the ticker is not ready
    // (29CD694-29CD6CC).
    assert_eq!(b.trigger(&trigger).ticker.next, 2215);

    // Without a wounded ally the attack goes on.
    let allies: Vec<_> = well.operators().map(|(id, _)| id).collect();
    for &ally in &allies {
        well.unit_mut(ally).hp = well.unit(ally).max_hp();
    }
    run_to(&mut well, 2213);
    assert_eq!(sp(&well, id), 6 << 32);
    let expected = [format!("2213 3 cast {hung} MeleeAttack 651 5153960960")];
    assert_eq!(rows(&well, hung, 2213), expected);
    assert_eq!(well.trigger(&trigger).ticker.next, 2215);
}

/// Registered at F2236 (#985605), while his melee lasts to F2243 (#986386).
#[test]
fn a_paid_replacement_waits_through_a_stun() {
    let mut b = replaced(2238);
    let id = unit(&b, 667);
    assert!(b.unit(id).replacement.is_some());
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    b.add_buff(id, None, stun).unwrap();
    // More SP do not pay for it again (2A7014C), although his trigger goes on searching.
    run_to(&mut b, 2240);
    fill(&mut b, id);
    advance_until(&mut b, |b| {
        let skill = b
            .unit(id)
            .replacement
            .as_ref()
            .expect("still the one that is paid");
        b.ability(&skill.ability).cast.active
    });
    let seen = rows(&b, 667, 2239);
    let cut = format!(
        "2239 3 cast_end 667 MeleeAttack 1 {0} {0}",
        5_153_960_960 - 25 * 143_165_440_i64
    );
    assert_eq!(seen[0], cut);
    assert!(!seen.iter().any(|r| r.contains(" sp ")), "{seen:#?}");
    // The flag ends in the update of F2269, then IDLE, and the trigger is due in F2272.
    assert_eq!(b.fixed_frame_cnt(), 2272);
}

/// An ability that stands in for the attack follows a change of the attack time like it (27C3AC0),
/// and hands on what is left.
#[test]
fn the_cooldown_of_a_replaced_attack_follows_the_attack_speed() {
    let mut b = replaced(1504);
    let id = unit(&b, 607);
    let skill = b.unit(id).parts.len() - 1;
    let before = b.part(id, skill).cooldown.remaining.raw_value();
    let faster = buff("faster", &[(Attribute::AttackSpeed, Op::Addition, 100.)]);
    b.add_buff(id, None, faster).unwrap();
    let after = b.part(id, skill).cooldown.remaining.raw_value();
    assert!((after - before / 2).abs() <= 2, "{before} {after}");
    // The cast keeps its 26 frames (F1503 to F1529) and now lasts longer than the cooldown.
    run_to(&mut b, 1528);
    assert!(b.unit(id).replacement.is_some());
    run_to(&mut b, 1529);
    let seen = rows(&b, 607, 1529);
    assert!(
        seen.contains(&"1529 7 cast_end 607 RangedAttack 0 0 0".into()),
        "{seen:#?}"
    );
    assert!(b.unit(id).replacement.is_none());
}

/// 2A53534 at the end of each update. The captured casts came from IDLE (#1009487-1009504); a stun, an
/// attack and BORN have static evidence only.
#[test]
fn an_automatic_skill_casts_in_the_first_update_that_allows_it() {
    let shown = |b: &BattleController, uid, frame| rows(b, uid, frame);
    let paid = 30_i64 << 32;
    let mut b = alone(CROISSANT, &[], |_| {});
    let id = only(&b);
    let uid = b.instance_uid(id);
    run_to(&mut b, 40);
    let mut stunned = b.clone();
    fill(&mut b, id);
    run_to(&mut b, 42);
    let period = Fp::from(20).raw_value();
    let left = period - 143_165_440;
    let cast = |frame: u32, from: i32, buff: u32| {
        [
            format!("{frame} 3 cast {uid} ActiveBuffAbility 0 {period}"),
            format!("{frame} 3 sp {uid} {paid} 0"),
            format!("{frame} 3 unit_state {uid} {from} 4"),
            format!("{frame} 7 buff_new {uid} {buff} {uid} moeshd_s_1"),
            format!("{frame} 7 buff_on {uid} {buff}"),
            format!("{} 7 unit_state {uid} 4 1", frame + 1),
            format!(
                "{} 7 cast_end {uid} ActiveBuffAbility 0 {left} {left}",
                frame + 1
            ),
        ]
    };
    assert_eq!(shown(&b, uid, 41), cast(41, 1, 1));

    // Every update asks again: the flag ends in that of F71, after the state.
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    stunned.add_buff(id, None, stun).unwrap();
    run_to(&mut stunned, 50);
    fill(&mut stunned, id);
    run_to(&mut stunned, 72);
    let mut expected = vec![format!("71 3 buff_off {uid} 1")];
    expected.extend(cast(71, 5, 2));
    assert_eq!(shown(&stunned, uid, 42), expected);

    // It starts full and does not wait for the end of BORN.
    let mut born = alone(CROISSANT, &[], |run| {
        let skill = run.squad[0].skill.as_mut().unwrap();
        skill.config.initial = skill.config.cost;
    });
    run_to(&mut born, 3);
    let uid = born.instance_uid(only(&born));
    let mut expected = vec![format!("1 5 unit_state {uid} -1 7")];
    expected.extend(cast(2, 7, 1));
    assert_eq!(rows(&born, uid, 1), expected);

    // It cuts a running attack.
    let mut b = replaced(1700);
    let id = unit(&b, 633);
    advance_until(&mut b, |b| b.part(id, 0).cast.active);
    fill(&mut b, id);
    let frame = b.fixed_frame_cnt() + 1;
    run_to(&mut b, frame);
    let kinds = rows(&b, 633, frame);
    let kinds: Vec<_> = kinds.iter().map(|r| r.split(' ').nth(2).unwrap()).collect();
    let expected = [
        "cast_end",
        "cast",
        "sp",
        "unit_state",
        "buff_new",
        "buff_on",
    ];
    assert_eq!(kinds, expected);
}
