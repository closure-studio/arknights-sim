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

fn charged(character: &str, ops: &[(u32, u8)]) -> (BattleController, InstanceId) {
    let mut b = alone(character, ops, |_| {});
    run_to(&mut b, 31);
    let id = only(&b);
    fill(&mut b, id);
    run_to(&mut b, 40);
    (b, id)
}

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

fn unit(b: &BattleController, uid: u32) -> InstanceId {
    let mut units = b.units().map(|(id, _)| id);
    units.find(|&id| b.instance_uid(id) == uid).unwrap()
}

pub(super) fn replaced(frame: u32) -> BattleController {
    let mut b = captured_battle(581, REPLACED);
    run_to(&mut b, frame);
    b
}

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
