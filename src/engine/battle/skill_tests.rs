use super::ability_tests::{SPOT, captured_battle, input};
use super::buff_tests::{buff, stunning};
use super::side_tests::{DATA, advance_until, start};
use super::*;
use crate::engine::{Attribute, InstanceId, Operation as Op, Panel, TickEvent};
use crate::entity::DamageType;
use crate::stage::{Input, Operation};
use crate::trace::{Header, Trace};

const BUBBLE: &str = "char_381_bubble";
const REFERENCE: &str = include_str!("../../../tests/references/70-p54.0.main_00-01.trace");
/// 15 s in raw, and what a tick leaves of them (71-p54c battle 0 #46370, #46454).
const LIFETIME: i64 = 64_424_509_440;
const NEXT: i64 = 64_281_344_000;

fn skill(b: &mut BattleController, id: InstanceId) -> &mut crate::entity::Skill {
    b.character_mut(id).skill.as_mut().unwrap()
}

fn sp(b: &BattleController, id: InstanceId) -> i64 {
    b.character(id).skill.as_ref().unwrap().sp.raw_value()
}

fn run_to(b: &mut BattleController, frame: u32) {
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
}

/// `character` with its first skill on (2,2) at F1, then `ops` as `(frame, op)`, some of them in one
/// frame, where no enemy comes.
fn alone(character: &str, ops: &[(u32, u8)], edit: impl FnOnce(&mut Run)) -> BattleController {
    let mut input = input(&[(character, 1, (2, 2), 1)]);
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
    run.stage.waves[0][0].pre_delay = 1000.;
    edit(&mut run);
    let mut b = start(run);
    run_to(&mut b, 1);
    b
}

fn only(b: &BattleController) -> InstanceId {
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
    let (mut head, body) = REFERENCE.split_once("F 0\n").unwrap();
    let without = head.replace(SKILL, "");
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
    head = with.as_ref().unwrap_or(&without);
    captured_battle(&format!("{head}F 0\n{body}"))
}

fn fill(b: &mut BattleController, id: InstanceId) {
    let skill = skill(b, id);
    skill.sp = Fp::from(skill.config.cost);
}

/// The rows of `uid` from `frame` on, each behind its frame. Blocking, flights and panels are not
/// shown.
fn rows(b: &BattleController, uid: u32, frame: u32) -> Vec<String> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let header = Header {
        stage_id: "s".into(),
        seed: 0,
        counter: 0,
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
        let shown = [
            "char_state",
            "skill",
            "cast",
            "cast_end",
            "effect",
            "anim_event",
            "buff_on",
            "buff_off",
            "char_finish",
            "die",
        ];
        let shown = shown.contains(&words[1]) && words[2] == uid.to_string();
        shown.then(|| format!("{frame} {line}"))
    };
    text.lines().skip(2).filter_map(row).collect()
}

/// `sp52` of 60-p53, 70-p54 and 71-p54c, battle 0: every change of the SP of UID 14 (Spot, F180)
/// and UID 19 (Bubble, F700). The frames before the cast are the same in all three.
#[test]
fn sp_changes_in_the_captured_frames() {
    let mut count = 0;
    for (word, cast, resumed) in [
        ("42020ff8", 975, 1456),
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

        let mut b = captured_battle(&REFERENCE.replace("op 4200665e", &format!("op {word}")));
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
        "593 5 cast_end 14 1 4438133760 4438133760",
        "593 5 char_state 14 2 4",
        "593 5 skill 14 171798691840",
        "593 7 buff_on 14 1 14 spot_s_1",
        "594 7 char_state 14 4 1",
        "594 7 cast_end 14 0 64281344000 64281344000",
        "595 3 char_state 14 1 2",
        "595 3 cast 14 14 10737418240",
        "612 9 anim_event 14",
        "612 9 anim_event 14",
        "613 7 effect 14 14",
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
        b.unit_mut(id).abilities[0].end_anim = ends;
        run_to(&mut b, 593);
        // SKILL plays nothing (2B74160), only IDLE after it does (2B713A8).
        assert_eq!(b.unit(id).playing.is_some(), !ends);
        run_to(&mut b, 594);
        assert!(b.unit(id).playing.is_none());
    }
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
        format!("41 3 char_state {uid} 1 5"),
        format!("71 3 buff_off {uid} 1"),
        format!("71 5 char_state {uid} 5 4"),
        format!("71 5 skill {uid} 171798691840"),
        format!("71 7 buff_on {uid} 2 {uid} spot_s_1"),
        format!("72 7 char_state {uid} 4 1"),
        format!("72 7 cast_end {uid} 0 {NEXT} {NEXT}"),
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
        format!("50 5 char_state {uid} 1 4"),
        format!("50 5 skill {uid} 171798691840"),
        format!("50 7 buff_on {uid} 1 {uid} spot_s_1"),
        format!("50 9 buff_on {uid} 2 0 stun"),
        format!("51 3 cast_end {uid} 1 {LIFETIME} {LIFETIME}"),
        format!("51 3 char_state {uid} 4 1"),
        format!("52 3 char_state {uid} 1 5"),
        format!("81 3 buff_off {uid} 2"),
        format!("82 3 char_state {uid} 5 1"),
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
        run.squad[0].panel.0[Panel::RESPAWN] = Fp::from(1).raw_value();
    });
    run_to(&mut b, 49);
    let id = only(&b);
    fill(&mut b, id);
    let uid = b.instance_uid(id);
    let mut dead = b.clone();
    run_to(&mut b, 199);
    assert_eq!((b.unit(id).mode, sp(&b, id)), (1, 0));
    let hp = b.unit(id).hp.raw_value();
    run_to(&mut b, 240);
    let left = [
        format!("200 5 char_finish {uid} 4 {hp}"),
        format!("200 5 char_state {uid} 1 -1"),
        format!("200 5 buff_off {uid} 1"),
    ];
    assert_eq!(rows(&b, uid, 200), left);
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
    dead.settle(None, id, Fp::from(1_000_000), DamageType::Physical);
    let count = dead.units().count();
    run_to(&mut dead, 229);
    let left = [
        format!("199 - char_finish {uid} 2 0"),
        format!("199 - char_state {uid} 1 6"),
        format!("199 - die {uid}"),
        format!("199 - char_state {uid} 6 -1"),
        format!("199 - buff_off {uid} 1"),
    ];
    assert_eq!(rows(&dead, uid, 199), left);
    // It lies there with its SP as it was until the recycle.
    assert_eq!(dead.units().count(), count - 1);
}

/// Static evidence only: 2B74540 while the operator is in SKILL, 2A511D4 while it is not.
#[test]
fn a_cast_ends_with_its_operator_before_the_buff_comes() {
    let ops = [(50, 2), (50, 1)];
    for (character, sp, order) in [
        (SPOT, 40_i64, ["cast_end", "char_state"]),
        (BUBBLE, 45, ["char_state", "cast_end"]),
    ] {
        let (mut b, id) = charged(character, &ops);
        let uid = b.instance_uid(id);
        run_to(&mut b, 60);
        let seen = rows(&b, uid, 50);
        let kinds: Vec<_> = seen.iter().map(|r| r.split(' ').nth(2).unwrap()).collect();
        let first = usize::from(character == SPOT);
        assert_eq!(seen[first], format!("50 5 skill {uid} {}", sp << 32));
        assert_eq!(kinds[first + 1], "char_finish");
        assert_eq!(kinds[first + 2..], order);
        assert!(
            seen.iter()
                .any(|r| r.contains(&format!("cast_end {uid} 1 ")))
        );
    }
}

#[test]
fn a_foreign_buff_outlives_the_skill() {
    let (mut b, id) = charged(SPOT, &[(50, 2)]);
    let base = b.unit(id).atk();
    run_to(&mut b, 60);
    let aura = buff("aura", &[(Attribute::Atk, Op::Addition, 5.)]);
    let held = b.add_buff(id, Some(id), aura).unwrap();
    run_to(&mut b, 500);
    assert_eq!(b.unit(id).mode, 1);
    run_to(&mut b, 501);
    assert_eq!(b.unit(id).mode, 0);
    assert_eq!(b.unit(id).atk(), base + Fp::from(5));
    assert!(b.remove_buff(held));
    assert_eq!(b.unit(id).atk(), base);
}

#[test]
fn a_key_that_the_skill_uses_is_refused() {
    let (mut b, id) = charged(SPOT, &[]);
    let count = b.trace().unwrap().len();
    let error = b.add_buff(id, None, buff("spot_s_1", &[])).unwrap_err();
    assert_eq!(error.field, "key");
    assert!(error.rule.contains("the skill of the target"), "{error}");
    assert_eq!(b.trace().unwrap().len(), count);
}

/// The SP is no reason to refuse here, only the effect.
#[test]
fn a_skill_that_still_runs_is_not_cast_again() {
    let mut b = alone(SPOT, &[(50, 2), (51, 2)], |run| {
        let config = run.squad[0].skill.as_mut().unwrap();
        (config.cost, config.initial) = (1, 1);
        config.recovers_during_effect = true;
    });
    run_to(&mut b, 49);
    let id = only(&b);
    let uid = b.instance_uid(id);
    run_to(&mut b, 500);
    assert_eq!(sp(&b, id), 1 << 32);
    run_to(&mut b, 501);
    let casts = rows(&b, uid, 40);
    let casts = casts.iter().filter(|r| r.contains(" skill "));
    let row = |frame| format!("{frame} 5 skill {uid} {}", 1_i64 << 32);
    assert_eq!(casts.collect::<Vec<_>>(), [&row(50), &row(501)]);
}

/// Bubble's skill has `_switchToState` 0 (2A630A0-2A63104). 57-refs #2543 has the bits of its DEF, and
/// 80-p55 battle 2 the same rows at F1870 (#942383-942513, #944327).
#[test]
fn a_skill_without_its_state_leaves_a_running_attack_alone() {
    let mut control = captured(None);
    let bubble = |b: &BattleController| b.operators().nth(1).map(|(id, _)| id);
    advance_until(&mut control, |b| {
        b.fixed_frame_cnt() > 2060
            && bubble(b).is_some_and(|id| b.unit(id).abilities[0].cast.is_some())
    });
    let id = bubble(&control).unwrap();
    let base = control.unit(id).panel.0[Panel::DEF];
    let cast = control.fixed_frame_cnt() + 1;
    let mut b = captured(Some((cast, "2147483784")));
    for battle in [&mut control, &mut b] {
        run_to(battle, cast + 36);
    }
    assert_eq!(sp(&b, id), 0);
    let raised = Fp::from_raw(base) * (Fp::from(1) + Fp::from_float(f32::from_bits(1_045_220_557)));
    assert_eq!(b.unit(id).panel.0[Panel::DEF], raised.raw_value());
    let extra = [
        format!("{cast} 5 skill 19 193273528320"),
        format!("{cast} 7 buff_on 19 1 19 multi_def"),
        // 35 s less one tick.
        format!("{} 7 cast_end 19 0 150180689920 150180689920", cast + 1),
    ];
    let expected = rows(&control, 19, cast);
    let kinds = ["effect 19", "cast_end 19 0"];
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
    let base = b.unit(id).panel;
    run_to(&mut b, 100);
    assert!(b.remove_buff_by_key(id, "spot_s_1"));
    assert_eq!((b.unit(id).mode, b.unit(id).panel), (1, base));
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
        format!("52 3 char_state {uid} 1 2"),
        format!("53 3 char_state {uid} 2 1"),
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
        format!("69 9 anim_event {uid}"),
        format!("70 6 buff_off {uid} 1"),
        format!("71 3 char_state {uid} 2 1"),
    ];
    assert_eq!(rows(&b, uid, 53), expected);
    assert!(b.unit(id).hp == Fp::from(500));
}

/// `_canSwitchDuringBorn` is 1 (2A63114-4C) and the exit of BORN locates (2B71248): static evidence
/// only, no exported skill starts full.
#[test]
fn an_operator_casts_in_the_frame_of_its_deployment() {
    let mut b = alone(SPOT, &[(1, 2)], |run| {
        let config = run.squad[0].skill.as_mut().unwrap();
        config.initial = config.cost;
    });
    let id = only(&b);
    let uid = b.instance_uid(id);
    assert!(b.character(id).located());
    run_to(&mut b, 3);
    let expected = [
        format!("1 5 char_state {uid} 7 4"),
        format!("1 5 skill {uid} 171798691840"),
        format!("1 7 buff_on {uid} 1 {uid} spot_s_1"),
        format!("2 7 char_state {uid} 4 1"),
        format!("2 7 cast_end {uid} 0 {NEXT} {NEXT}"),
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
    run.stage.waves[0][0].pre_delay = 1000.;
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
        Event::Cast { uid, target, .. } => Some((r.frame, uid, target)),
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
    let more = b.add_buff(id, None, more).unwrap();
    b.unit_mut(id).hp = Fp::from(1);
    run_to(&mut b, 52);
    assert!(b.unit(id).abilities[1].cast.is_some());
    assert!(b.remove_buff_by_key(id, "spot_s_1"));
    assert!(b.remove_buff(more) && b.operators().count() == 0);
    let expected = [
        format!("52 3 char_state {uid} 1 2"),
        format!("52 3 cast {uid} {uid} 10737418240"),
        format!("52 - buff_off {uid} 1"),
        format!("52 - buff_off {uid} 2"),
        format!("52 - char_finish {uid} 2 0"),
        format!("52 - char_state {uid} 2 6"),
        format!("52 - die {uid}"),
        format!("52 - char_state {uid} 6 -1"),
    ];
    assert_eq!(rows(&b, uid, 52), expected);
    assert_eq!(b.unit(id).mode, 0);
}
