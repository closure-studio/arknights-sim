//! The flag that keeps 1 HP and the stun after a skill, by the skill `skchr_ghost_2` in the row of an
//! operator that runs.
use crate::common::{
    CHARS, ID, MIRROR, PREFABS, Root, SABER, SKILLS, SLIME, TEMPLATES, replay, shipped,
};
use crate::modes::copy;
use crate::skills::{cast_of, component, member, nested, prefab_with, refused};
use crate::slots::{NCBOW, SPOT, arena, attack_time, input};
use crate::stun::{BLOCKER, OPERATOR, find};
use crate::unit_modes::{edited, read, record};
use arknights_sim::engine::{
    Attribute, AttributeModifier, BattleController, Buff, Flag, Fp, Operation as Op, Phase,
};
use arknights_sim::stage::{GameData, Operation, PrefabData, Run, UnitRef};
use arknights_sim::trace::{Event, Record};
use serde_json::json;
use std::sync::Arc;

const GHOST: &str = "skchr_ghost_2";
const PROTECTION: &str = "ghost_s_2";
const ACTIVE: &str = "Torappu.Battle.Abilities.ActiveBuffAbility";
const AFTER: &str = "Torappu.Battle.Abilities.BuffAfterAffecting";

/// Spot has 300 HP, his card is ready after a second, and his skill is charged from the start. He
/// blocks `enemy`, whose hits take `damage` each.
fn arrange(enemy: &str, damage: i32, cost: i32) -> (Root, GameData) {
    let (root, _) = arena(enemy, |row| {
        row["attributes"]["atk"]["m_value"] = json!(225 + damage);
        attack_time(1.)(row);
    });
    let mut spot = shipped(CHARS, SPOT);
    let frames = &mut spot["phases"][0]["attributesKeyFrames"];
    for frame in frames.as_array_mut().unwrap() {
        (frame["data"]["maxHp"], frame["data"]["respawnTime"]) = (json!(300), json!(1));
    }
    spot["skills"][0]["skillId"] = json!(GHOST);
    std::fs::write(root.0.join(CHARS), json!({ SPOT: spot }).to_string()).unwrap();
    let mut skill = shipped(SKILLS, GHOST);
    for level in skill["levels"].as_array_mut().unwrap() {
        (level["spData"]["spCost"], level["spData"]["initSp"]) = (json!(cost), json!(cost));
    }
    std::fs::write(root.0.join(SKILLS), json!({ GHOST: skill }).to_string()).unwrap();
    let data = root.data();
    (root, data)
}

/// Spot at F1, then `ops` as `(frame, op)`.
fn begin(data: &GameData, level: i32, ops: &[(u32, u8)]) -> BattleController {
    begin_with((data, &PREFABS), level, ops)
}

fn begin_with(
    (data, prefabs): (&GameData, &PrefabData),
    level: i32,
    ops: &[(u32, u8)],
) -> BattleController {
    let mut input = input(&[BLOCKER]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, level);
    let deploy = input.operations[0];
    let op = |&(frame, op): &(u32, u8)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..deploy
    };
    input.operations.extend(ops.iter().map(op));
    let run = Run::load(data, ID, prefabs, &input).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// What becomes of the first Spot from `from` on: frame, phase, or 0 outside a tick, and event.
fn story(b: &BattleController, from: u32) -> Vec<(u32, usize, String)> {
    let buffs = replay::buffs(b);
    // Before and after the last write. A hit that changes nothing has none.
    let mut hp = (0, 0);
    let mut word = |r: &Record| {
        Some(match &r.event {
            Event::Sp {
                uid: OPERATOR,
                before,
                after,
            } if after < before => "skill".into(),
            Event::BuffOn {
                uid: OPERATOR,
                buff: buff @ 1..,
            } => {
                let (source, key) = buffs[buff];
                format!("{key} by {source}")
            }
            Event::BuffOff {
                uid: OPERATOR,
                buff,
            } => format!("off {buff}"),
            Event::Panel {
                uid: OPERATOR,
                hp: own,
                ..
            } => {
                hp = (*own, *own);
                return None;
            }
            Event::Hp {
                uid: OPERATOR,
                before,
                after,
            } => {
                assert_eq!(*before, hp.1);
                hp.1 = *after;
                return None;
            }
            Event::Modify {
                uid: OPERATOR,
                target_type: 0,
                real,
                applied: 1,
                ..
            } => {
                let before = std::mem::replace(&mut hp.0, hp.1);
                assert_eq!(hp.1 - before, *real);
                format!("{} to {}", before >> 32, hp.1 >> 32)
            }
            Event::Modify {
                uid: OPERATOR,
                applied: 0,
                ..
            } => "cancel".into(),
            Event::UnitState {
                uid: OPERATOR,
                from,
                to,
            } if [*from, *to].contains(&5) => format!("{from}>{to}"),
            Event::Block { uid: OPERATOR, .. } => "block".into(),
            Event::Unblock { uid: OPERATOR, .. } | Event::UnblockAll { uid: OPERATOR, .. } => {
                "release".into()
            }
            Event::HpZero { uid: OPERATOR, .. } => "zero".into(),
            Event::Log {
                log_type: 3,
                source,
                extra,
                ..
            } if source.uid == OPERATOR => format!("finish {extra}"),
            _ => return None,
        })
    };
    let phase = |p| Phase::ALL.iter().position(|&other| other == p).unwrap() + 1;
    let records = b.trace().unwrap().iter();
    records
        .filter_map(|r| Some((r.frame, r.phase.map_or(0, phase), word(r)?)))
        .filter(|row| row.0 >= from)
        .collect()
}

#[track_caller]
fn assert_story(b: &BattleController, from: u32, expected: &[(u32, usize, &str)]) {
    let actual = story(b, from);
    let actual: Vec<_> = actual
        .iter()
        .map(|(f, p, w)| (*f, *p, w.as_str()))
        .collect();
    assert_eq!(actual, expected);
}

/// 12 s are 360 steps of 143165440 raw and 49152 raw more, so the 361st ends them.
#[test]
fn the_protection_holds_until_the_expiry_and_a_stun_follows_each_cast() {
    let (_root, data) = arrange(SLIME, 500, 1);
    let mut b = begin(&data, 7, &[(30, 2), (31, 2)]);
    replay::advance_to(&mut b, 1054);
    // 2A2DCA0: two deck previews and one enemy template before uid 4; buffs are battle-local.
    let mut expected = vec![
        (26, 3, "block"),
        (30, 5, "skill"),
        (30, 7, "ghost_s_2 by 4"),
        (37, 7, "300 to 1"),
    ];
    // The block goes on, and no hit is cancelled.
    expected.extend((68..=378).step_by(31).map(|frame| (frame, 7, "1 to 1")));
    expected.extend([
        (391, 3, "off 1"),
        (391, 3, "stun by 4"),
        (391, 3, "release"),
        (392, 3, "2>5"),
        // The second operation waits for the end of the stun; the SP has been there since F422.
        (692, 3, "off 2"),
        (692, 5, "skill"),
        (692, 7, "ghost_s_2 by 4"),
        (693, 3, "5>1"),
        (1053, 3, "off 3"),
        (1053, 3, "stun by 4"),
        (1054, 3, "1>5"),
    ]);
    assert_story(&b, 1, &expected);
}

/// The hit of a melee comes in P7, and that of a projectile in P3 after the update of its target.
#[test]
fn a_hit_in_the_frame_of_the_expiry_kills_once() {
    for (enemy, cast, expiry) in [(SLIME, 17, 378), (NCBOW, 43, 404)] {
        let (_root, data) = arrange(enemy, 500, 1);
        let mut b = begin(&data, 7, &[(cast, 2)]);
        replay::advance_to(&mut b, expiry + 400);
        let mut story = story(&b, expiry);
        assert!(
            story.iter().all(|&(frame, ..)| frame == expiry),
            "{story:?}"
        );
        story.retain(|(_, _, word)| word != "release" && !word.contains('>'));
        let words: Vec<_> = story.iter().map(|(_, _, word)| word.as_str()).collect();
        let expected = ["off 1", "stun by 4", "zero", "off 2", "finish 2", "1 to 0"];
        assert_eq!(words, expected);
    }
}

/// The timer of the skill ends within 42950 raw of zero (303B484) and its buff at zero (2744640):
/// after 300 steps of 10 s 40960 raw are left.
#[test]
fn the_stun_follows_the_timer_of_the_skill_and_not_its_buff() {
    let (_root, data) = arrange(SLIME, 500, 12);
    let mut b = begin(&data, 1, &[(30, 2), (31, 2)]);
    replay::advance_to(&mut b, 691);
    let expected = [
        (330, 3, "stun by 4"),
        (330, 3, "release"),
        (331, 3, "2>5"),
        (331, 3, "off 1"),
        (631, 3, "off 2"),
        (632, 3, "5>1"),
        // The 12 SP come from F331 on, through the stun: 30 steps leave 4096 raw of a second.
        (691, 5, "skill"),
        (691, 7, "ghost_s_2 by 4"),
    ];
    assert_story(&b, 317, &expected);

    let (_root, data) = arrange(SLIME, 0, 1);
    let mut b = begin(&data, 7, &[(30, 2)]);
    replay::advance_to(&mut b, 100);
    let id = find(&b, OPERATOR);
    assert!(b.remove_buff_by_key(id, PROTECTION));
    replay::advance_to(&mut b, 391);
    let mut story = story(&b, 100);
    story.retain(|(_, _, word)| word.starts_with("off") || word.starts_with("stun"));
    let expected = [(100, 0, "off 1".into()), (391, 3, "stun by 4".into())];
    assert_eq!(story, expected);
}

/// 274CB74: with the key of the protection, which has the higher priority, the stun waits for the end of
/// that, one update after its own start, and counts down meanwhile. Loading refused the key.
#[test]
fn a_stun_with_the_key_of_the_protection_acts_after_it() {
    let (_root, data) = arrange(SLIME, 500, 12);
    let (_export, prefabs) = prefab_with(GHOST, AFTER, "_buffs.0.buffKey", json!(PROTECTION));
    let mut b = begin_with((&data, &prefabs), 1, &[(30, 2)]);
    replay::advance_to(&mut b, 640);
    let expected = [
        (330, 3, "ghost_s_2 by 4"),
        (331, 3, "off 1"),
        (331, 3, "release"),
        (332, 3, "2>5"),
        (631, 3, "off 2"),
        (632, 3, "5>1"),
    ];
    assert_story(&b, 317, &expected);
}

#[test]
fn nothing_follows_a_skill_whose_operator_has_left() {
    let (_root, data) = arrange(SLIME, 0, 1);
    // The second one comes in time for the stun of the first, but has cast nothing.
    let mut b = begin(&data, 7, &[(30, 2), (200, 1), (240, 0)]);
    replay::advance_to(&mut b, 236);
    let expected = [(200, 5, "off 1"), (200, 5, "finish 4"), (200, 5, "release")];
    assert_story(&b, 200, &expected);
    replay::advance_to(&mut b, 700);
    let stunned = |b: &BattleController| {
        let buffs = replay::buffs(b);
        let mut records = b.trace().unwrap().iter();
        records.any(|r| matches!(r.event, Event::BuffOn { buff: buff @ 1.., .. } if buffs[&buff].1 == "stun"))
    };
    assert_eq!(b.operators().count(), 1);
    assert!(!stunned(&b));

    // Without its buff the next hit kills.
    let (_root, data) = arrange(SLIME, 500, 1);
    let mut b = begin(&data, 7, &[(30, 2)]);
    replay::advance_to(&mut b, 100);
    let id = find(&b, OPERATOR);
    assert!(b.remove_buff_by_key(id, PROTECTION));
    replay::advance_to(&mut b, 700);
    assert!(b.operators().count() == 0 && !stunned(&b));
}

#[test]
fn the_skill_of_specter_loads_from_its_row_and_its_prefab() {
    // The row and the prefab alone: a run still refuses her branch.
    for (level, cost, initial, seconds, atk) in [(1, 45, 20, 10, 0.4), (7, 43, 30, 12, 1.)] {
        let m = member("char_143_ghost", 1, 1, level);
        let unit = MIRROR.assemble(&PREFABS, UnitRef::Member(&m)).unwrap();
        let skill = unit.skill.as_ref().unwrap();
        assert_eq!((skill.sp.cost, skill.sp.initial), (cost, initial));
        let buff = Buff {
            key: PROTECTION.into(),
            lifetime: Some(Fp::from(seconds)),
            modifiers: vec![AttributeModifier {
                attribute: Attribute::Atk,
                operation: Op::Multiplier,
                value: Fp::from_float(atk),
            }],
            flags: vec![Flag::Undeadable],
        };
        assert_eq!(cast_of(&unit), (false, false, buff));
    }
}

#[test]
fn what_no_battle_executes_after_a_skill_is_refused_by_its_field() {
    let (_root, data) = arrange(SLIME, 0, 1);
    let m = member(SPOT, 0, 0, 7);
    let prefab = format!("{GHOST} level 7 prefab {GHOST}");
    let mut r = record("skill", GHOST);
    let buff = nested(component(&mut r, AFTER), "_buffs.0").clone();
    let flags = "attributes.abnormalFlags";
    let own = |path: &str| format!("_buffs.0.{path}");
    for (class, path, value) in [
        (AFTER, "_onlyCheckOnStopAffect".to_owned(), json!(1)),
        (AFTER, "_buffs".into(), json!([])),
        (AFTER, "_buffs".into(), json!([buff, buff])),
        (AFTER, own("overrideType"), json!(5)),
        (AFTER, own(flags), json!([0, 20])),
        (ACTIVE, own(flags), json!([6, 20])),
    ] {
        let (_root, prefabs) = prefab_with(GHOST, class, &path, value);
        if !path.ends_with("overrideType") {
            let mut b = begin_with((&data, &prefabs), 7, &[(100, 2)]);
            replay::advance_to(&mut b, 101);
            assert!(
                b.trace()
                    .unwrap()
                    .iter()
                    .any(|r| matches!(r.event, Event::Sp { before, after, .. } if after < before))
            );
            continue;
        }
        let class = class.rsplit('.').next().unwrap();
        let path = path.replace(".0.", "[0].");
        refused(&data, &prefabs, &m, &format!("{prefab} {class}.{path}"));
    }

    let first = component(&mut r, AFTER)[0].as_i64().unwrap();
    copy(&mut r, first, 70);
    let (_export, prefabs) = edited(&[SLIME], "skill", GHOST, &r);
    let mut b = begin_with((&data, &prefabs), 7, &[(100, 2)]);
    replay::advance_to(&mut b, 101);
    assert!(
        b.trace()
            .unwrap()
            .iter()
            .any(|r| matches!(r.event, Event::Sp { before, after, .. } if after < before))
    );
}

/// 273E858-8A4: without its entry the stun has the `lifeTime` of the prefab, which is 0, so that it is over
/// at its start and stuns no one. Loading refused it.
/// What follows a skill can be any buff, here one with DEF for the ten seconds and without the stun. Loading asked
/// for STUNNED and for no modifier (stage/prefab/skill.rs `stun`).
#[test]
fn what_follows_a_skill_can_change_an_attribute_instead() {
    let (_root, data) = arrange(SLIME, 20, 12);
    let mut r = record("skill", GHOST);
    let own = component(&mut r, AFTER);
    *nested(own, "_buffs.0.attributes.abnormalFlags") = json!([]);
    *nested(own, "_buffs.0.attributes.attributeModifiers") = json!([[2, 0, "40a00000", 0, 0]]);
    let (_export, prefabs) = edited(&[SLIME, SABER], "skill", GHOST, &r);
    let mut b = begin_with((&data, &prefabs), 1, &[(30, 2)]);
    replay::advance_to(&mut b, 380);
    let mut story = story(&b, 300);
    story.retain(|(_, _, word)| word.contains("to") || word.contains("by") || word.contains('5'));
    let expected = [
        (316, 7, "120 to 100".into()),
        (330, 3, "stun by 4".into()),
        (347, 7, "100 to 85".into()),
        (378, 7, "85 to 70".into()),
    ];
    assert_eq!(story, expected);
}

#[test]
fn a_stun_without_a_lifetime_is_over_at_its_start() {
    let (root, _) = arrange(SLIME, 0, 1);
    let mut skills = read(root.0.join(SKILLS).to_str().unwrap());
    let board = &mut skills[GHOST]["levels"][6]["blackboard"];
    board.as_array_mut().unwrap().retain(|e| e["key"] != "stun");
    std::fs::write(root.0.join(SKILLS), skills.to_string()).unwrap();
    let mut b = begin(&root.data(), 7, &[(30, 2)]);
    replay::advance_to(&mut b, 420);
    let mut story = story(&b, 100);
    story.retain(|(_, _, word)| !word.contains(" to "));
    let expected = ["off 1", "off 2"].map(|word| (391, 3, word.to_owned()));
    assert_eq!(story, expected);
}

/// The buff of the cast and the stun after it, each at its start.
#[test]
fn each_buff_of_a_skill_does_what_its_template_lists() {
    let (root, _) = arrange(SLIME, 500, 1);
    let file = root.0.join(TEMPLATES);
    let mut table = read(file.to_str().unwrap());
    let cost = table["kill_to_add_cost"]["eventToActions"]["ON_TARGET_KILLED"].clone();
    table["empty"]["eventToActions"] = json!({ "ON_BUFF_START": cost });
    std::fs::write(&file, table.to_string()).unwrap();
    let mut b = begin(&root.data(), 7, &[(30, 2)]);
    replay::advance_to(&mut b, 400);
    let costs = b.trace().unwrap().iter();
    let costs = costs.filter(|r| matches!(r.event, Event::CostMod { uid: OPERATOR, .. }));
    let frames: Vec<_> = costs.map(|r| r.frame).collect();
    // The first is that of its deployment.
    assert_eq!(frames, [1, 30, 391]);
}

/// B4 of review 1: the protection ends after this time and not after its 12 s (273F6FC, 273F898), so that
/// the hit of F68 kills. The loader once refused the entry.
#[test]
fn a_skill_can_set_the_remaining_time_of_its_buffs() {
    let (root, _) = arrange(SLIME, 500, 1);
    let mut skills = read(root.0.join(SKILLS).to_str().unwrap());
    let board = &mut skills[GHOST]["levels"][6]["blackboard"];
    let entry = json!({ "key": "buff_remaining_time", "value": 1 });
    board.as_array_mut().unwrap().push(entry);
    std::fs::write(root.0.join(SKILLS), skills.to_string()).unwrap();
    let data = root.data();
    let mut b = begin(&data, 7, &[(30, 2)]);
    replay::advance_to(&mut b, 100);
    let mut story = story(&b, 1);
    story.retain(|(_, _, word)| word != "release" && word != "block");
    let expected = [
        (30, 5, "skill"),
        (30, 7, "ghost_s_2 by 4"),
        (37, 7, "300 to 1"),
        (61, 3, "off 1"),
        (68, 7, "zero"),
        (68, 7, "finish 2"),
        (68, 7, "1 to 0"),
    ];
    let expected = expected.map(|(frame, phase, word)| (frame, phase, word.to_owned()));
    assert_eq!(story, expected);
}
