//! Talents: what loading takes and refuses, the passive buffs, evasion and the default mode.
use crate::common::{
    BREAKS, BUFFS, CHARS, DB, ID, MIRROR, PREFABS, Root, SKILLS, SLIME, TEMPLATES, replay, shipped,
    shipped_enemy,
};
use crate::members::CROISSANT;
use crate::modes::{add, object};
use crate::skills::{component, nested};
use crate::slots::{NCBOW, RANG, SPOT, arena, attack_time, input, stage};
use crate::stun::{BLOCKER, ENEMY, OPERATOR, find};
use crate::unit_modes::{YOKAI, edited, exported, field, read, record};
use arknights_sim::engine::{BattleController, Buff, EnemyState, Flag, Fp};
use arknights_sim::stage::{GameData, Input, Operation, PrefabData, Run};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};
use std::sync::Arc;

const DURIN: &str = "char_501_durin";
const STEWARD: &str = "char_210_stward";
const ADNACHIEL: &str = "char_211_adnach";
const BUBBLE: &str = "char_381_bubble";
const ATTACHMENT: &str = "Torappu.Battle.Abilities.PassiveAttachmentAbility";
const WIZARD: &str = "enemy_1011_wizard_2";
const SHIELD: &str = "enemy_1006_shield";
const TALENT: &str = "Torappu.Battle.Talent";
const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
const SECONDARY: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";
/// The selectors of the two modes of Steward.
const DEFAULT_SELECTOR: i64 = 2503492059624658327;
const TALENT_SELECTOR: i64 = 3896639843862599063;
/// The first values that `randomImp` draws with the seed of the references (55-a battle 3).
const FIRST: [u32; 5] = [1049624946, 1055121514, 1061212173, 1063787352, 1032827630];

/// Gives the talent of an operator the ability of Durin, with one buff for each key and template.
pub(super) fn passive(record: &mut Value, buffs: &[(&str, &str)]) {
    let host = field(component(record, TALENT), "m_GameObject")[1]
        .as_i64()
        .unwrap();
    let objects = record.as_array_mut().unwrap();
    let mut replaced = Vec::new();
    objects.retain(|o| {
        let class = o[1].as_str().unwrap();
        let goes = o[2][0] == json!([0, host]) && class != TALENT && class != "Transform";
        if goes {
            replaced.push(json!([[0, o[0]]]));
        }
        !goes
    });
    let links = object(record, host)[2][0].as_array_mut().unwrap();
    links.retain(|link| !replaced.contains(link));
    let mut durin = self::record("character", DURIN);
    add(record, component(&mut durin, PASSIVE).take(), 70, host);
    let ability = component(record, PASSIVE);
    let list = field(ability, "_buffs");
    *list = json!(vec![list[0].clone(); buffs.len()]);
    for (i, (key, template)) in buffs.iter().enumerate() {
        *nested(ability, &format!("_buffs.{i}.buffKey")) = json!(key);
        *nested(ability, &format!("_buffs.{i}.templateKey")) = json!(template);
    }
}

/// The export with `character`, whose talent has this buff.
fn with_passive(character: &str, key: &str, template: &str) -> (Root, PrefabData) {
    let mut r = record("character", character);
    passive(&mut r, &[(key, template)]);
    edited(&[WIZARD, NCBOW, SLIME], "character", character, &r)
}

/// `cut` with a talent of `character` that is unlocked from the start and has this blackboard.
pub(super) fn unlock(cut: &mut Value, character: &str, board: &[(&str, f32)]) {
    let candidates = &mut cut[CHARS][character]["talents"][0]["candidates"];
    let mut candidate = candidates[0].take();
    candidate["unlockCondition"] = json!({ "phase": 0, "level": 1 });
    let entry = |&(key, value): &(&str, f32)| json!({ "key": key, "value": value });
    candidate["blackboard"] = board.iter().map(entry).collect();
    *candidates = json!([candidate]);
}

/// The stage of [`arena`] with `enemy`, whose attack is `atk`, and an [`unlock`]ed talent.
pub(super) fn duel(
    enemy: &str,
    atk: i32,
    character: &str,
    board: &[(&str, f32)],
) -> (Root, GameData) {
    let (root, _) = arena(enemy, |row| {
        row["attributes"]["atk"]["m_value"] = json!(atk);
        attack_time(1.)(row);
    });
    let mut cut = json!({ CHARS: { character: shipped(CHARS, character) } });
    unlock(&mut cut, character, board);
    std::fs::write(root.0.join(CHARS), cut[CHARS].to_string()).unwrap();
    let data = root.data();
    (root, data)
}

pub(super) fn begin(data: &GameData, prefabs: &PrefabData, input: &Input) -> BattleController {
    let run = Run::load(data, ID, prefabs, input).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// Beside the way of the enemy, in its range from its spawn.
fn bait(character: &str) -> Input {
    input(&[(character, 1, (2, 1), 2)])
}

/// What became of the hits on `unit` until `end`: the reason that cancelled each, and the draw that
/// came before it, with the chance of its dice.
type Hit = (Option<i32>, Option<(u32, u32, f32)>);
fn hits(b: &mut BattleController, unit: u32, end: u32) -> Vec<Hit> {
    replay::advance_to(b, end);
    let mut hits: Vec<Hit> = Vec::new();
    let mut draw = None;
    let mut written = 0;
    let mut rows = b.trace().unwrap().iter().map(|r| &r.event);
    while let Some(event) = rows.next() {
        match event {
            Event::Draw { index, value } => {
                let Some(&Event::Dice { prob, hit }) = rows.next() else {
                    panic!("a draw for something else");
                };
                let roll = (f64::from_bits(*value) as f32).to_bits();
                let drawn = (*index as u32 - 1, roll, f32::from_bits(prob));
                assert_eq!(draw.replace((drawn, hit)), None);
            }
            Event::Hp { uid, before, after } if *uid == unit => written = after - before,
            Event::Modify {
                uid,
                target_type: 0,
                real,
                applied,
                reason,
                ..
            } if *uid == unit => {
                assert_eq!(*real, std::mem::take(&mut written));
                let reason = (*applied == 0).then_some(*reason);
                let drawn = draw.take().map(|(drawn, hit)| {
                    assert_eq!(hit == 1, reason == Some(2));
                    drawn
                });
                hits.push((reason, drawn));
            }
            _ => {}
        }
    }
    assert_eq!(draw, None);
    hits
}

fn buffs(b: &BattleController) -> Vec<(u32, u32, u32, &str)> {
    let buffs = replay::buffs(b);
    let records = b.trace().unwrap().iter();
    let on = records.filter_map(|r| match r.event {
        Event::BuffOn {
            uid,
            buff: buff @ 1..,
        } => {
            let (source, key) = buffs[&buff];
            Some((uid, buff, source, key))
        }
        _ => None,
    });
    on.collect()
}

#[test]
fn durin_evades_arts_damage_from_the_level_that_unlocks_his_talent() {
    let (_root, data) = arena(WIZARD, |row| {
        row["attributes"]["atk"]["m_value"] = json!(100);
        attack_time(1.)(row);
    });
    let mut input = bait(DURIN);
    input.squad[0].level = 29;
    let mut b = begin(&data, &PREFABS, &input);
    let locked = hits(&mut b, OPERATOR, 240);
    assert!(locked.len() >= 5);
    assert!(locked.iter().all(|&hit| hit == (None, None)));
    assert_eq!(buffs(&b), []);

    input.squad[0].level = 30;
    let mut b = begin(&data, &PREFABS, &input);
    let expected = FIRST.map(|value| (f32::from_bits(value) <= 0.5).then_some(2));
    let expected = (0..).zip(FIRST).zip(expected);
    let expected: Vec<Hit> = expected
        .map(|((index, value), reason)| (reason, Some((index, value, 0.5))))
        .collect();
    assert_eq!(hits(&mut b, OPERATOR, 240)[..5], expected);
    assert_eq!(buffs(&b), [(OPERATOR, 1, OPERATOR, "durin_t_1")]);
}

#[test]
fn each_deployment_has_its_own_talent_buffs() {
    let (_root, data) = arena(SLIME, |_| {});
    // Spot holds the enemy, so the game goes on.
    let mut input = input(&[BLOCKER, (DURIN, 2, (2, 1), 2)]);
    input.squad[1].level = 30;
    let [holder, deploy] = input.operations[..] else {
        unreachable!()
    };
    let at = |frame: u32, op| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..deploy
    };
    input.operations = vec![holder, deploy, at(60, 1), at(2400, 0)];
    let mut b = begin(&data, &PREFABS, &input);
    replay::advance_to(&mut b, 2410);
    let on = buffs(&b);
    let [first, second] = on[..] else {
        panic!("{on:?}")
    };
    assert_eq!((first.1, second.1), (1, 2));
    assert_ne!(first.0, second.0);
    assert_eq!((first.0, second.0), (first.2, second.2));
    let off = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::BuffOff { uid, buff } => Some((r.frame, uid, buff)),
        _ => None,
    });
    assert_eq!(off.collect::<Vec<_>>(), [(60, first.0, 1)]);
}

#[test]
fn a_template_evades_only_its_types_of_damage() {
    for (enemy, template, draws) in [
        (WIZARD, "evade_magic", true),
        (WIZARD, "evade_physical", false),
        (WIZARD, "evade", true),
        (NCBOW, "evade_magic", false),
        (NCBOW, "evade_physical", true),
        (NCBOW, "evade", true),
    ] {
        let (_root, data) = duel(enemy, 10, RANG, &[("prob", 1.)]);
        let (_export, prefabs) = with_passive(RANG, "rang_t_1", template);
        let hits = hits(&mut begin(&data, &prefabs, &bait(RANG)), OPERATOR, 200);
        assert!(hits.len() >= 3);
        for hit in hits {
            assert_eq!((hit.0, hit.1.is_some()), (draws.then_some(2), draws));
        }
    }
}

#[test]
fn a_chance_is_compared_with_the_tolerance_of_dice() {
    let first = f32::from_bits(FIRST[0]);
    for (board, reason, draws) in [
        (vec![], None, false),
        (vec![("prob", 0.)], None, false),
        (vec![("prob", 0.9e-5)], None, false),
        (vec![("prob", 1.1e-5)], None, true),
        (vec![("prob", first - 1.1e-5)], None, true),
        (vec![("prob", first - 0.9e-5)], Some(2), true),
        (vec![("prob", 1.)], Some(2), true),
    ] {
        let chance = |prob| Fp::from_float(prob).as_float();
        let expected = (reason, draws.then(|| (0, FIRST[0], chance(board[0].1))));
        let (_root, data) = duel(NCBOW, 10, RANG, &board);
        let (_export, prefabs) = with_passive(RANG, "rang_t_1", "evade_physical");
        let hits = hits(&mut begin(&data, &prefabs, &bait(RANG)), OPERATOR, 100);
        assert_eq!(hits[0], expected, "{board:?}");
    }
}

/// 2A78108 and 2689934 copy the board of a talent as it is, and a lookup takes the first entry of its key
/// (4351C7C-CF0), also where the buff adds none of its own (4350C48).
#[test]
fn the_first_of_two_entries_of_a_talent_counts() {
    let draw = Some((0, FIRST[0], 1.));
    for (board, expected) in [
        ([("prob", 0.), ("PROB", 1.)], (None, None)),
        ([("PROB", 1.), ("prob", 0.)], (Some(2), draw)),
    ] {
        let (_root, data) = duel(NCBOW, 10, RANG, &board);
        let (_export, prefabs) = with_passive(RANG, "rang_t_1", "evade_physical");
        let hits = hits(&mut begin(&data, &prefabs, &bait(RANG)), OPERATOR, 100);
        assert_eq!(hits[0], expected, "{board:?}");
    }
}

#[test]
fn an_evaded_hit_gives_sp_and_leaves_the_unit_alone() {
    let (root, _) = duel(NCBOW, 1_000_000, SPOT, &[("prob", 1.)]);
    let mut skills = json!({ "skchr_spot_1": shipped(SKILLS, "skchr_spot_1") });
    let level = &mut skills["skchr_spot_1"]["levels"][0]["spData"];
    (level["spType"], level["spCost"], level["initSp"]) = (json!(4), json!(2), json!(0));
    std::fs::write(root.0.join(SKILLS), skills.to_string()).unwrap();
    let data = root.data();
    let (_export, prefabs) = with_passive(SPOT, "spot_t_1", "evade_physical");
    let mut input = input(&[BLOCKER]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
    let casts = Operation {
        stamp: (150f32 / 30.).to_bits(),
        op: 2,
        ..input.operations[0]
    };
    input.operations.push(casts);
    let skill = |b: &BattleController| {
        let mut records = b.trace().unwrap().iter();
        records.any(|r| matches!(r.event, Event::Sp { before, after, .. } if after < before))
    };
    let mut b = begin(&data, &prefabs, &input);
    let evaded = hits(&mut b, OPERATOR, 200);
    assert!(evaded.len() >= 3);
    assert!(evaded.iter().all(|hit| hit.0 == Some(2) && hit.1.is_some()));
    assert!(skill(&b));
    for r in b.trace().unwrap() {
        assert!(!matches!(
            r.event,
            Event::HpZero { .. } | Event::Log { log_type: 3, .. }
        ));
    }

    // UNHURTABLE comes first: no draw and no SP.
    let mut b = begin(&data, &prefabs, &input);
    replay::advance_to(&mut b, 5);
    let invincible = Buff {
        key: "invincible".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![Flag::Invincible],
    };
    let id = find(&b, OPERATOR);
    b.add_buff(id, None, invincible).unwrap();
    let cancelled = hits(&mut b, OPERATOR, 200);
    assert_eq!(cancelled, vec![(Some(1), None); evaded.len()]);
    assert!(!skill(&b));
}

#[test]
fn passive_modifiers_change_the_hp_at_birth_but_not_the_recorded_panel() {
    let mut r = record("character", SPOT);
    passive(&mut r, &[("noirc_t_1", "empty"), ("second", "empty")]);
    let ability = component(&mut r, PASSIVE);
    // Attribute 0 is max_hp, 2 is def; the last flag but one takes the value of the blackboard.
    *nested(ability, "_buffs.0.attributes.attributeModifiers") =
        json!([[0, 1, "00000000", 1, 0], [2, 1, "00000000", 1, 0]]);
    let (_export, prefabs) = edited(&[NCBOW], "character", SPOT, &r);
    let (_root, data) = duel(NCBOW, 500, SPOT, &[("max_hp", 0.12), ("def", 0.12)]);
    let mut b = begin(&data, &prefabs, &input(&[BLOCKER]));
    replay::advance_to(&mut b, 100);
    let words: Vec<_> = b.trace().unwrap().iter().collect();
    let at = |wanted: &dyn Fn(&Event) -> bool| words.iter().position(|r| wanted(&r.event));
    let first = at(&|e| matches!(e, Event::BuffOn { buff: 1, .. })).unwrap();
    let init = at(&|e| matches!(e, Event::Init { uid: OPERATOR, .. })).unwrap();
    let on = buffs(&b);
    assert_eq!(
        on.iter().map(|b| (b.1, b.3)).collect::<Vec<_>>(),
        [(1, "noirc_t_1"), (2, "second")]
    );
    assert!(first < init);
    let Event::Init { slots: raw, .. } = &words[init].event else {
        unreachable!()
    };
    let panel = words.iter().find_map(|r| match &r.event {
        Event::Panel { uid, hp, slots } if *uid == OPERATOR => Some((*hp, slots)),
        _ => None,
    });
    let (hp, slots) = panel.unwrap();
    let scale = i128::from((Fp::from(1) + Fp::from_float(0.12)).raw_value());
    let scaled = |value: i64| ((i128::from(value) * scale) >> 32) as i64;
    assert_eq!(slots, raw);
    assert_eq!(hp, scaled(raw.0[0]));
    let hit = words.iter().find_map(|r| match r.event {
        Event::Hp {
            uid: OPERATOR,
            before,
            after,
        } => Some((before, after - before)),
        _ => None,
    });
    let attack = Fp::from(500).raw_value();
    assert_eq!(hit, Some((hp, -(attack - scaled(raw.0[2])))));
}

/// Two enemies on the way of [`arena`], the second a second behind the first.
fn pair(first: &str, second: &str) -> (Root, GameData) {
    let (root, _) = stage(first, |level, _| {
        let reference =
            |key| json!({ "useDb": true, "id": key, "level": 0, "overwrittenData": null });
        level["enemyDbRefs"] = json!([reference(first), reference(second)]);
        for (route, key) in [first, second].iter().enumerate() {
            level["routes"][route] = level["routes"][0].clone();
            level["routes"][route]["motionMode"] = json!(i32::from(*key == YOKAI));
        }
        let actions = level["waves"][0]["fragments"][0]["actions"].as_array_mut();
        let actions = actions.unwrap();
        let mut behind = actions[0].clone();
        (behind["key"], behind["routeIndex"]) = (json!(second), json!(1));
        behind["preDelay"] = json!(behind["preDelay"].as_i64().unwrap() + 1);
        actions.push(behind);
    });
    let mut rows = [first, second].map(shipped_enemy);
    for row in &mut rows {
        row["value"][0]["enemyData"]["attributes"]["maxHp"]["m_value"] = json!(100_000);
    }
    let table = json!({ "enemies": rows });
    std::fs::write(root.0.join(DB), table.to_string()).unwrap();
    let data = root.data();
    (root, data)
}

/// The key of the first enemy that `character` shoots, deployed as both are on their way.
fn first_target(data: &GameData, prefabs: &PrefabData, character: &str, phase: usize) -> String {
    let mut input = input(&[(character, 120, (2, 1), 2)]);
    input.squad[0].phase = phase;
    let mut b = begin(data, prefabs, &input);
    replay::advance_to(&mut b, 240);
    let operator = b.instance_uid(b.operators().next().unwrap().0);
    let mut records = b.trace().unwrap().iter();
    let cast = records.find_map(|r| match r.event {
        Event::Cast { uid, target, .. } if uid == operator => Some(target),
        _ => None,
    });
    let target = find(&b, cast.expect("no cast"));
    let mut enemies = b.enemies();
    let (_, enemy) = enemies.find(|(id, _)| *id == target).unwrap();
    enemy.prefab_key().into()
}

#[test]
fn steward_aims_at_the_highest_def_once_his_talent_is_unlocked() {
    let enemies = [SLIME, SHIELD];
    let export = exported(&enemies, |_, _| None);
    let prefabs = export.prefabs();
    let (_root, data) = pair(SLIME, SHIELD);
    let target = |phase| first_target(&data, &prefabs, STEWARD, phase);
    assert_eq!([target(0), target(1)], [SLIME, SHIELD]);
}

/// The unlocked keys decide the default mode (2B5FCFC) before the skill index keeps a talent from its
/// operator (2B5FD8C).
#[test]
fn a_talent_of_another_skill_still_names_the_default_mode() {
    let mut r = record("character", STEWARD);
    *field(component(&mut r, TALENT), "_checkValidBySkillIndex") = json!([1]);
    let (_export, prefabs) = edited(&[SLIME, SHIELD], "character", STEWARD, &r);
    let (_root, data) = pair(SLIME, SHIELD);
    let target = |phase| first_target(&data, &prefabs, STEWARD, phase);
    assert_eq!([target(0), target(1)], [SLIME, SHIELD]);
}

#[test]
fn adnachiel_aims_at_ranged_enemies_once_his_talent_is_unlocked() {
    let export = exported(&[NCBOW, YOKAI], |_, _| None);
    let prefabs = export.prefabs();
    let (_root, data) = pair(NCBOW, YOKAI);
    let target = |phase| first_target(&data, &prefabs, ADNACHIEL, phase);
    assert_eq!([target(0), target(1)], [YOKAI, NCBOW]);
}

/// Steward with the selectors of Adnachiel: the first mode prefers flyers, and that of the talent has
/// `_postFilter` 6 and prefers enemies with ranged attacks.
#[test]
fn a_talent_mode_prefers_ranged_enemies_and_then_flyers() {
    let mut r = record("character", STEWARD);
    let secondary = component(&mut record("character", RANG), SECONDARY).take();
    for (id, filter, preference) in [(DEFAULT_SELECTOR, 4, 0), (TALENT_SELECTOR, 6, 1)] {
        let selector = object(&mut r, id);
        let owner = selector[2][0].clone();
        *selector = secondary.clone();
        (selector[0], selector[2][0]) = (json!(id), owner);
        *field(selector, "_postFilter") = json!(filter);
        *field(selector, "_secondaryFilter") = json!(preference);
    }
    let (_export, prefabs) = edited(&[SLIME, NCBOW, YOKAI], "character", STEWARD, &r);
    for (first, second, phase, expected) in [
        (NCBOW, YOKAI, 0, YOKAI),
        (NCBOW, YOKAI, 1, NCBOW),
        (YOKAI, NCBOW, 1, NCBOW),
        (SLIME, YOKAI, 1, YOKAI),
    ] {
        let (_root, data) = pair(first, second);
        let target = first_target(&data, &prefabs, STEWARD, phase);
        assert_eq!(target, expected, "{first} {second} {phase}");
    }
}

/// Spot heals in his second mode, which the talent makes the default, and the skill holds the first.
#[test]
fn the_end_of_a_skill_returns_to_the_default_mode() {
    let mut spot = record("character", SPOT);
    passive(&mut spot, &[]);
    *field(component(&mut spot, TALENT), "_defaultModeIndex") = json!(1);
    let mut skill = record("skill", "skchr_spot_1");
    let active = component(&mut skill, "Torappu.Battle.Abilities.ActiveBuffAbility");
    *nested(active, "_buffs.0.blackboard") = json!([["mode", "00000000", ""]]);
    let export = exported(&[SLIME], |kind, key| match (kind, key) {
        ("character", SPOT) => Some(spot.clone()),
        ("skill", "skchr_spot_1") => Some(skill.clone()),
        _ => None,
    });
    let prefabs = export.prefabs();
    let (root, _) = duel(SLIME, 100, SPOT, &[]);
    let mut skills = json!({ "skchr_spot_1": shipped(SKILLS, "skchr_spot_1") });
    let level = &mut skills["skchr_spot_1"]["levels"][0];
    (level["spData"]["initSp"], level["duration"]) = (level["spData"]["spCost"].clone(), json!(10));
    std::fs::write(root.0.join(SKILLS), skills.to_string()).unwrap();
    let data = root.data();

    let mut input = input(&[BLOCKER]);
    (input.squad[0].skill, input.squad[0].skill_level) = (0, 1);
    input.operations.push(Operation {
        stamp: (300f32 / 30.).to_bits(),
        op: 2,
        ..input.operations[0]
    });
    let mut b = begin(&data, &prefabs, &input);
    replay::advance_to(&mut b, 900);
    let records = b.trace().unwrap().iter();
    let casts = records.filter_map(|r| match r.event {
        Event::Cast { uid, target, .. } if uid == OPERATOR => Some((r.frame, target)),
        _ => None,
    });
    let (mut heals, mut attacks) = (Vec::new(), Vec::new());
    for (frame, target) in casts {
        let list = if target == ENEMY {
            &mut attacks
        } else {
            &mut heals
        };
        list.push(frame);
    }
    assert!(attacks.len() >= 3);
    assert!(
        attacks.iter().all(|frame| (300..=600).contains(frame)),
        "{attacks:?}"
    );
    assert!(
        heals.iter().all(|frame| !(301..600).contains(frame)),
        "{heals:?}"
    );
    assert!(heals[0] < 300 && *heals.last().unwrap() > 600, "{heals:?}");
}

/// Both are `disableOverride` 0, so a hit that the first lets through draws no second number.
#[test]
fn of_two_passives_with_one_key_only_the_first_acts() {
    let mut r = record("character", RANG);
    passive(
        &mut r,
        &[("one", "evade_physical"), ("one", "evade_physical")],
    );
    let (_export, prefabs) = edited(&[NCBOW], "character", RANG, &r);
    let (_root, data) = duel(NCBOW, 10, RANG, &[("prob", 0.2)]);
    let mut b = begin(&data, &prefabs, &bait(RANG));
    let hits = hits(&mut b, OPERATOR, 400);
    assert_eq!(buffs(&b).len(), 2);
    let drawn = hits.iter().map(|hit| hit.1.unwrap().1);
    assert_eq!(drawn.take(5).collect::<Vec<_>>(), FIRST);
}

/// Puts this text in the place of the events of a template.
pub(super) fn act(root: &Root, template: &str, events: &str) -> GameData {
    let file = root.0.join(TEMPLATES);
    let mut table = read(file.to_str().unwrap());
    table[template]["eventToActions"] = json!("events");
    let text = table.to_string().replace("\"events\"", events);
    std::fs::write(file, text).unwrap();
    root.data()
}

/// The node of the shipped `template` at this place.
pub(super) fn node(template: &str, event: &str, index: usize) -> Value {
    shipped(TEMPLATES, template)["eventToActions"][event][index].take()
}

/// Each event of a template runs its own nodes at its own moment, whatever the order of their keys: a
/// hit scales the attack and then what the defence leaves, and the kill brings its cost once.
#[test]
fn a_template_acts_in_each_of_its_events() {
    let calculate = node("airforce_enhance", "ON_CALCULATE_DAMAGE", 1);
    let output = node("ghost_t_2[e_002]", "ON_OUTPUT_DAMAGE", 0);
    let killed = node("kill_to_add_cost", "ON_TARGET_KILLED", 0);
    let mut events = [
        format!("\"ON_CALCULATE_DAMAGE\":[{calculate}]"),
        format!("\"ON_OUTPUT_DAMAGE\":[{output}]"),
        format!("\"ON_TARGET_KILLED\":[{killed}]"),
    ];
    let board = [("atk_scale", 2.), ("damage_scale", 1.5), ("cost", 3.)];
    let (root, _) = duel(NCBOW, 10, RANG, &board);
    let mut table = read(root.0.join(DB).to_str().unwrap());
    let enemy = &mut table["enemies"][0]["value"][0]["enemyData"]["attributes"];
    enemy["maxHp"]["m_value"] = json!(1000);
    std::fs::write(root.0.join(DB), table.to_string()).unwrap();
    let (_export, prefabs) = with_passive(RANG, "rang_t_1", "airforce_enhance");
    let fight = |events: &str| {
        let data = act(&root, "airforce_enhance", events);
        let mut b = begin(&data, &prefabs, &bait(RANG));
        replay::advance_to(&mut b, 170);
        b.trace().unwrap().to_vec()
    };
    let hits = |records: &[Record]| {
        let hit = |r: &Record| match r.event {
            Event::Modify {
                uid: ENEMY,
                target_type: 0,
                amount,
                real,
                ..
            } => Some((amount, real)),
            _ => None,
        };
        records.iter().filter_map(hit).collect::<Vec<_>>()
    };
    let plain = fight("{}");
    let atk = plain.iter().find_map(|r| match &r.event {
        Event::Init { uid, slots, .. } if *uid == OPERATOR => Some(slots.0[1]),
        _ => None,
    });
    let amount = hits(&plain)[0].0 + atk.unwrap();
    let acts = fight(&format!("{{{}}}", events.join(",")));
    assert_eq!(hits(&acts)[0], (amount, -(amount + (amount >> 1))));
    let end = acts.iter().filter_map(|r| match r.event {
        Event::UnitState { uid: ENEMY, to, .. } if to == EnemyState::Dead as i32 => Some(0),
        Event::CostMod { delta, .. } if delta > 0 => Some(delta),
        _ => None,
    });
    assert_eq!(end.collect::<Vec<_>>(), [0, 3]);
    events.reverse();
    assert_eq!(fight(&format!("{{{}}}", events.join(","))), acts);
}

/// Bubble with these nodes and what the hits of 200 frames bring, each a list that `hit` ends: the
/// draws, the buffs on the enemy and `miss` before a hit that is cancelled.
fn countered(nodes: &[&Value], prob: f32) -> Vec<Vec<String>> {
    let board = [("atk", -0.05), ("duration", 5.), ("prob", prob)];
    let (root, _) = duel(NCBOW, 10, BUBBLE, &board);
    let events = json!({ "ON_TAKE_DAMAGE": nodes }).to_string();
    let data = act(&root, "bubble_t_1", &events);
    let mut b = begin(&data, &PREFABS, &input(&[(BUBBLE, 1, (1, 1), 1)]));
    replay::advance_to(&mut b, 200);
    let buffs = replay::buffs(&b);
    let mut hits: Vec<Vec<String>> = Vec::new();
    let mut before = Vec::new();
    for r in b.trace().unwrap() {
        match &r.event {
            Event::Draw { .. } => before.push("draw".into()),
            Event::BuffOn {
                uid: ENEMY,
                buff: buff @ 1..,
            } => before.push(buffs[buff].1.into()),
            Event::Modify {
                uid: OPERATOR,
                target_type: 0,
                applied,
                ..
            } => {
                before.extend((*applied == 0).then(|| "miss".into()));
                hits.push(std::mem::take(&mut before));
            }
            _ => {}
        }
    }
    hits
}

#[test]
fn each_node_that_creates_a_buff_brings_its_own_in_order() {
    let verify = node("bubble_t_1", "ON_TAKE_DAMAGE", 0);
    let create = |key: &str| {
        let mut create = node("bubble_t_1", "ON_TAKE_DAMAGE", 1);
        create["_buff"]["buffKey"] = json!(key);
        create
    };
    let (one, two) = (create("one"), create("two"));
    let hits = countered(&[&verify, &one, &one, &two, &one], 0.);
    assert!(hits.len() >= 3);
    assert_eq!(hits, vec![vec!["one", "one", "two", "one"]; hits.len()]);
}

/// Evade, IfNot, CreateBuff is in no shipped template: a counter to the hits that are not evaded.
#[test]
fn a_new_combination_of_nodes_runs_without_a_recipe() {
    let evade = node("evade_physical", "ON_TAKE_DAMAGE", 0);
    let unless = json!({ "$type": "Torappu.Battle.Action.Nodes+IfNot, Assembly-CSharp" });
    let create = node("bubble_t_1", "ON_TAKE_DAMAGE", 1);
    let hits = countered(&[&evade, &unless, &create], 0.5);
    let expected = FIRST.map(|value| match f32::from_bits(value) <= 0.5 {
        true => ["draw", "miss"],
        false => ["draw", "bubble_t_1[atk_down]"],
    });
    assert!(expected.contains(&["draw", "miss"]));
    assert_eq!(hits[..5], expected);
}

fn refusal(data: &GameData, prefabs: &PrefabData) -> String {
    let error = Run::load(data, ID, prefabs, &bait(RANG)).err();
    error.expect("accepted").to_string()
}

#[test]
fn talent_board_and_range_fields_do_not_bypass_ability_validation() {
    let (_root, data) = duel(NCBOW, 10, RANG, &[("prob", 1.)]);
    let refused = |edit: &dyn Fn(&mut Value), field: &str| {
        let mut r = record("character", RANG);
        passive(&mut r, &[("rang_t_1", "evade_physical")]);
        edit(&mut r);
        let (_export, prefabs) = edited(&[NCBOW], "character", RANG, &r);
        let error = Run::load(&data, ID, &prefabs, &bait(RANG))
            .err()
            .unwrap_or_else(|| panic!("accepted {field}"))
            .to_string();
        assert!(error.contains(field), "{field}\n{error}");
    };
    for name in [
        "_overwriteParentRangeId",
        "_overrideDefaultRangeId",
        "_fromRawDataToSkill",
        "_applyTalentRange",
        "_writeRangeIdToProjectileBlackboard",
        "_affectWhenNotRootTalent",
        "_scaleCertainKeyFlag",
        "_scaleCertainMode",
    ] {
        let mut r = record("character", RANG);
        passive(&mut r, &[("rang_t_1", "evade_physical")]);
        *field(component(&mut r, TALENT), name) = json!(1);
        let (_export, prefabs) = edited(&[NCBOW], "character", RANG, &r);
        Run::load(&data, ID, &prefabs, &bait(RANG)).unwrap();
    }
    for path in [
        "_interruptAbilityOnDetach",
        "_ignoreIfOwnerDead",
        "_forceAsDmgOrHealAbility",
    ] {
        let mut r = record("character", RANG);
        passive(&mut r, &[("rang_t_1", "evade_physical")]);
        *nested(component(&mut r, PASSIVE), path) = json!(1);
        let (_export, prefabs) = edited(&[NCBOW], "character", RANG, &r);
        Run::load(&data, ID, &prefabs, &bait(RANG)).unwrap();
    }
    // Inline buffs resolve by templateKey, even without a named buffKey.
    let (_export, prefabs) = with_passive(RANG, "", "evade_physical");
    Run::load(&data, ID, &prefabs, &bait(RANG)).unwrap();
    for (path, value) in [
        ("_selector", json!([0, 1])),
        ("_buffs.0.buffKey", json!("two words")),
        ("_buffs.0.triggerLifeType", json!(3)),
        ("_buffs.0.overrideType", json!(5)),
        ("_buffs.0.blackboard", json!([[null, "3f800000", ""]])),
    ] {
        let edit = |r: &mut Value| *nested(component(r, PASSIVE), path) = value.clone();
        let named = path.replace(".0.", "[0].");
        refused(&edit, &named);
    }
    let modifier = "_buffs.0.attributes.attributeModifiers";
    let edit = |r: &mut Value| {
        *nested(component(r, PASSIVE), modifier) = json!([[99, 1, "00000000", 1, 0]]);
    };
    let kind = "attributes.attributeModifiers[0].attributeType";
    refused(&edit, &format!("PassiveBuffAbility._buffs[0].{kind}"));
    let edit = |r: &mut Value| passive(r, &[("rang_t_1", "no_such_template")]);
    refused(&edit, "template no_such_template");
    // Another component on the object of the talent.
    let edit = |r: &mut Value| {
        let host = field(component(r, TALENT), "m_GameObject")[1]
            .as_i64()
            .unwrap();
        let mut spot = record("character", SPOT);
        let validator = component(&mut spot, "Torappu.Battle.TargetValidator").take();
        add(r, validator, 71, host);
    };
    // A neighbouring validator is not an ability behaviour (T7).
    let mut r = record("character", RANG);
    passive(&mut r, &[("rang_t_1", "evade_physical")]);
    edit(&mut r);
    let (_export, prefabs) = edited(&[NCBOW], "character", RANG, &r);
    Run::load(&data, ID, &prefabs, &bait(RANG)).unwrap();
}

#[test]
fn a_buff_template_that_no_run_executes_is_refused_by_its_field() {
    let (root, _) = duel(NCBOW, 10, RANG, &[("prob", 1.)]);
    let (_export, prefabs) = with_passive(RANG, "rang_t_1", "evade_physical");
    let file = root.0.join(TEMPLATES);
    let original = read(file.to_str().unwrap());
    let nodes = "/evade_physical/eventToActions/ON_TAKE_DAMAGE";
    let evade = original.pointer(nodes).unwrap()[0].clone();
    let events = "eventToActions.ON_TAKE_DAMAGE";
    for (path, value, field) in [
        (
            "/evade_physical/eventToActions".into(),
            json!(null),
            "eventToActions".into(),
        ),
        (
            "/evade_physical/eventToActions".into(),
            json!({ "ON_STAGE_END": [evade] }),
            "eventToActions.ON_STAGE_END".into(),
        ),
        (nodes.into(), json!([null]), format!("{events}[0]")),
        (
            nodes.into(),
            json!([evade, { "$type": "Other" }]),
            format!("{events}[1].$type"),
        ),
        (
            format!("{nodes}/0/$type"),
            json!("Other"),
            format!("{events}[0].$type"),
        ),
        (
            format!("{nodes}/0/_damageMask"),
            json!("NO_MASK"),
            format!("{events}[0]._damageMask"),
        ),
        (
            format!("{nodes}/0/_applyWayFilter"),
            json!("NO_WAY"),
            format!("{events}[0]._applyWayFilter"),
        ),
        (
            "/evade_physical/onEventPriority".into(),
            json!("HIGH"),
            "onEventPriority".into(),
        ),
    ] {
        let mut table = original.clone();
        *table.pointer_mut(&path).unwrap() = value;
        std::fs::write(&file, table.to_string()).unwrap();
        let error = refusal(&root.data(), &prefabs);
        let expected = format!("{RANG}.talents[0].candidates[0] template evade_physical.{field}: ");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

#[test]
fn a_template_is_needed_only_by_an_active_talent() {
    let (root, _) = arena(SLIME, |_| {});
    let file = root.0.join(TEMPLATES);
    let mut table = read(file.to_str().unwrap());
    table
        .as_object_mut()
        .unwrap()
        .remove("evade_magic")
        .unwrap();
    std::fs::write(&file, table.to_string()).unwrap();
    let data = root.closed();
    let mut input = bait(DURIN);
    input.squad[0].level = 29;
    Run::load(&data, ID, &PREFABS, &input).unwrap();
    input.squad[0].level = 30;
    let error = Run::load(&data, ID, &PREFABS, &input).err().unwrap();
    assert!(error.to_string().contains("evade_magic"), "{error}");
}

#[test]
fn a_default_mode_that_no_run_executes_is_refused_and_a_missing_one_ignored() {
    let (_root, data) = duel(NCBOW, 10, STEWARD, &[]);
    let load = |index: i32| {
        let mut r = record("character", STEWARD);
        *field(component(&mut r, TALENT), "_defaultModeIndex") = json!(index);
        let selector = object(&mut r, TALENT_SELECTOR);
        *field(selector, "_postFilter") = json!(999);
        let (_export, prefabs) = edited(&[NCBOW], "character", STEWARD, &r);
        Run::load(&data, ID, &prefabs, &bait(STEWARD)).map_err(|e| e.to_string())
    };
    let error = load(1).err().unwrap();
    let field = format!("{STEWARD}._modes[1]._attackTrigger.selector._postFilter: not registered");
    assert!(error.contains("squad[1].default mode 1: "), "{error}");
    assert!(error.contains(&field), "{error}");
    for index in [-1, 2] {
        load(index).unwrap();
    }
}

#[test]
fn the_other_exported_talent_is_refused_by_its_first_field() {
    let mut input = input(&[("char_226_hmau", 150, (2, 2), 1)]);
    (input.squad[0].phase, input.squad[0].level) = (1, 1);
    let error = Run::load(&MIRROR, ID, &PREFABS, &input).err().unwrap();
    let field = "template hmau_t_1.eventToActions.ON_OUTPUT_MODIFIER[0].$type: no part is registered for CheckTargetInRange";
    let expected = format!("char_226_hmau.talents[0].candidates[0] {field}");
    let error = error.to_string();
    assert!(error.contains(&expected), "{expected}\n{error}");
}

#[test]
fn an_attachment_that_no_run_executes_is_refused_by_its_field() {
    const VALIDATOR: &str = "Torappu.Battle.TargetValidator";
    let (_root, data) = duel(NCBOW, 10, SPOT, &[("prob", 0.2), ("duration", 3.)]);
    let load = |edit: &dyn Fn(&mut Value)| {
        let mut r = record("character", SPOT);
        edit(&mut r);
        let (_export, prefabs) = edited(&[NCBOW], "character", SPOT, &r);
        Run::load(&data, ID, &prefabs, &input(&[BLOCKER])).map_err(|e| e.to_string())
    };
    let modifiers = "_additiveActiveBuffs.0.attributes.attributeModifiers";
    load(&|_| {}).unwrap();
    load(&|r| *nested(component(r, ATTACHMENT), modifiers) = json!([[0, 1, "3f000000", 0, 0]]))
        .unwrap();
    load(&|r| *nested(component(r, ATTACHMENT), modifiers) = json!([[7, 1, "00000000", 0, 0]]))
        .unwrap();
    for (class, path, value) in [
        (ATTACHMENT, "_targetFamilyMask", json!(1)),
        (ATTACHMENT, "_probKey", json!("prob")),
        (VALIDATOR, "_targetOptions.targetSide", json!(2)),
        (VALIDATOR, "_targetOptions.targetMotion", json!(1)),
        (VALIDATOR, "_targetOptions.targetCategory", json!(1)),
        (VALIDATOR, "_targetOptions.enableAdvancedOptions", json!(1)),
    ] {
        let error = load(&|r| *nested(component(r, class), path) = value.clone());
        error.unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    load(&|r| *nested(component(r, ATTACHMENT), "_targetValidator") = json!([0, 0])).unwrap();
    let error = load(&|r| *nested(component(r, ATTACHMENT), "_targetFamilyMask") = json!(32));
    assert!(
        error
            .err()
            .unwrap()
            .contains("_targetFamilyMask: require only ability family bits")
    );
}

#[test]
fn a_node_that_no_run_executes_is_refused_by_its_field() {
    let (root, _) = duel(NCBOW, 10, RANG, &[("atk", -0.05), ("duration", 5.)]);
    let file = root.0.join(TEMPLATES);
    let original = read(file.to_str().unwrap());
    for (template, event, node, path, value) in [
        (
            "airforce_enhance",
            "ON_CALCULATE_DAMAGE",
            0,
            "_checkApplyWay",
            json!("bad"),
        ),
        (
            "airforce_enhance",
            "ON_CALCULATE_DAMAGE",
            1,
            "_filterApplyWay",
            json!("bad"),
        ),
        (
            "airforce_enhance",
            "ON_CALCULATE_DAMAGE",
            1,
            "$type",
            json!("Other"),
        ),
        (
            "bubble_t_1",
            "ON_TAKE_DAMAGE",
            0,
            "_targetOptions.targetSide",
            json!("OTHER"),
        ),
        (
            "bubble_t_1",
            "ON_TAKE_DAMAGE",
            1,
            "_buffOwner",
            json!("NOBODY"),
        ),
        (
            "bubble_t_1",
            "ON_TAKE_DAMAGE",
            1,
            "_buff.overrideType",
            json!("OTHER"),
        ),
        (
            "bubble_t_1",
            "ON_TAKE_DAMAGE",
            1,
            "_buff.buffKey",
            json!("two words"),
        ),
        (
            "attacker_trait[e_002]",
            "ON_CALCULATE_DAMAGE",
            0,
            "_checkBlockedBySourceToken",
            json!("bad"),
        ),
    ] {
        let (_export, prefabs) = with_passive(RANG, "rang_t_1", template);
        std::fs::write(&file, original.to_string()).unwrap();
        Run::load(&root.data(), ID, &prefabs, &bait(RANG)).unwrap();
        let mut table = original.clone();
        let nodes = &mut table[template]["eventToActions"][event];
        let pointer = format!("/{node}/{}", path.replace('.', "/"));
        *nodes.pointer_mut(&pointer).unwrap() = value;
        std::fs::write(&file, table.to_string()).unwrap();
        let error = refusal(&root.data(), &prefabs);
        let expected = format!("template {template}.eventToActions.{event}[{node}].{path}: ");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

#[test]
fn a_buff_for_another_unit_may_give_a_counter() {
    let aura = "Torappu.Battle.Abilities.AuraAbility";
    let board = [
        ("atk", -0.05),
        ("duration", 5.),
        ("moeshd_t_1[aura].atk", -0.05),
        ("moeshd_t_1[aura].duration", 5.),
    ];
    for (character, class, list) in [
        (SPOT, ATTACHMENT, "_additiveActiveBuffs"),
        (CROISSANT, aura, "_buffs"),
    ] {
        let mut r = record("character", character);
        let template = format!("{list}.0.templateKey");
        *nested(component(&mut r, class), &template) = json!("bubble_t_1");
        let (_export, prefabs) = edited(&[NCBOW], "character", character, &r);
        let (_root, data) = duel(NCBOW, 10, character, &board);
        let input = input(&[(character, 1, (1, 1), 1)]);
        Run::load(&data, ID, &prefabs, &input).unwrap();
    }
}

/// Writes the table without `empty` and returns the error.
pub(super) fn without_empty(root: &Root, load: impl Fn(&GameData) -> Option<String>) -> String {
    let file = root.0.join(TEMPLATES);
    let mut table = read(file.to_str().unwrap());
    table.as_object_mut().unwrap().remove("empty");
    std::fs::write(&file, table.to_string()).unwrap();
    load(&root.closed()).expect("accepted")
}

#[test]
fn the_buff_of_a_counter_needs_its_template() {
    let board = [("atk", -0.05), ("duration", 5.), ("prob", 1.)];
    let (root, _) = duel(SLIME, 300, BUBBLE, &board);
    let input = input(&[(BUBBLE, 1, (1, 1), 1)]);
    let load = |data: &GameData| Run::load(data, ID, &PREFABS, &input).err();
    let error = without_empty(&root, |data| load(data).map(|e| e.to_string()));
    let expected = format!(
        "{BUBBLE}.talents[0].candidates[0] template bubble_t_1.eventToActions.ON_TAKE_DAMAGE[1]\
         ._buff.templateKey empty: require a template of this name"
    );
    assert!(error.contains(&expected), "{expected}\n{error}");
}

/// B4 of review 1: native takes this entry for the time that is left (273F6FC, 273F898), also of a buff
/// without an end. The loader once refused it.
#[test]
fn a_talent_can_set_the_remaining_time_of_its_buff() {
    let entry = "buff_remaining_time";
    let ends = |prefabs: &PrefabData, board: &[(&str, f32)]| {
        let (_root, data) = duel(WIZARD, 10, RANG, board);
        let mut b = begin(&data, prefabs, &bait(RANG));
        replay::advance_to(&mut b, 200);
        let rows = b.trace().unwrap().iter();
        let mut rows = rows.filter_map(|r| match r.event {
            Event::BuffOff { buff: 1, .. } => Some(r.frame),
            _ => None,
        });
        rows.next()
    };
    let (_export, prefabs) = with_passive(RANG, "one", "evade");
    assert_eq!(ends(&prefabs, &[("prob", 1.)]), None);
    // 31 updates from its deployment in F1.
    let second = ends(&prefabs, &[("prob", 1.), (entry, 1.)]);
    assert_eq!(second, Some(32));
    let other = [("prob", 1.), ("Buff_Remaining_Time", 1.)];
    assert_eq!(ends(&prefabs, &other), second);

    // Only its own entries reach a buff that strips the board.
    let mut r = record("character", RANG);
    passive(&mut r, &[("one", "evade")]);
    let strips = "_buffs.0.stripBlackboardParamsWithBuffKey";
    *nested(component(&mut r, PASSIVE), strips) = json!(1);
    let (_export, prefabs) = edited(&[WIZARD], "character", RANG, &r);
    let own = [("one.prob", 1.), ("one.buff_remaining_time", 1.)];
    assert_eq!(ends(&prefabs, &own), second);
    assert_eq!(ends(&prefabs, &[("one.prob", 1.), (entry, 1.)]), None);
}

/// 273F8EC-273FA2C: the prefab of the talent has a count and a first interval, its board another interval.
/// Such a buff did not load once.
#[test]
fn a_buff_of_a_talent_triggers_as_its_prefab_and_its_board_say() {
    let mut r = record("character", RANG);
    passive(&mut r, &[("one", "evade")]);
    let float = |seconds: f32| json!(format!("{:08x}", seconds.to_bits()));
    for (path, value) in [
        ("triggerLifeType", json!(1)),
        ("triggerCnt", json!(3)),
        ("triggerInterval", float(9.)),
        ("firstTriggerInterval", float(0.5)),
    ] {
        *nested(component(&mut r, PASSIVE), &format!("_buffs.0.{path}")) = value;
    }
    let (_export, prefabs) = edited(&[WIZARD], "character", RANG, &r);
    let (root, data) = duel(WIZARD, 10, RANG, &[("pay", 7.), ("interval", 1.)]);
    let path = root.0.join(TEMPLATES);
    let mut table = read(path.to_str().unwrap());
    table["evade"]["eventToActions"] = json!({ "ON_BUFF_TRIGGER": [{
        "$type": "Torappu.Battle.Action.Nodes+ModifyCost, Assembly-CSharp",
        "_sourceType": "BUFF_OWNER",
        "_forceToDisplayNumber": false,
        "_forceToDisplayNegativeNumber": false,
        "_blackboardKey": "pay",
    }] });
    std::fs::write(&path, table.to_string()).unwrap();
    let mut b = begin(&data, &prefabs, &bait(RANG));
    replay::advance_to(&mut b, 200);
    let rows = b.trace().unwrap().iter();
    let paid = rows.filter_map(|r| match r.event {
        Event::CostMod { delta: 7, .. } => Some(r.frame),
        _ => None,
    });
    // Its first update is that of F2, after its deployment in F1.
    assert_eq!(paid.collect::<Vec<_>>(), [16, 46, 76]);
}

/// A buff that strips the board of its talent still takes the lifetime of the whole one if its key has
/// none (273FC58-273FE7C), but nothing else, and never that of the prefab (1 s here).
#[test]
fn the_lifetime_of_a_buff_that_strips_the_board_falls_back_to_the_whole_board() {
    let mut r = record("character", SPOT);
    let attachment = component(&mut r, ATTACHMENT);
    let buff = "_additiveActiveBuffs.0";
    *nested(attachment, &format!("{buff}.lifeTime")) = json!("3f800000");
    let whole = edited(&[NCBOW], "character", SPOT, &r);
    let strip = format!("{buff}.stripBlackboardParamsWithBuffKey");
    *nested(component(&mut r, ATTACHMENT), &strip) = json!(1);
    let stripped = edited(&[NCBOW], "character", SPOT, &r);
    let load = |prefabs: &PrefabData, board: &[(&str, f32)]| {
        let (_root, data) = duel(NCBOW, 10, SPOT, board);
        Run::load(&data, ID, prefabs, &input(&[BLOCKER])).map_err(|e| e.to_string())
    };
    // An update takes 143165576 raw, a little less than a thirtieth of a second.
    let own = ("spot_t_1.prob", 0.2);
    for (board, ticks) in [
        ([own, ("duration", 3.), ("x", 1.)], 91),
        ([own, ("duration", 3.), ("spot_t_1.duration", 2.)], 61),
    ] {
        let run = load(&stripped.1, &board).unwrap();
        let mut b = replay::recorded(Arc::new(run), 0);
        replay::advance_to(&mut b, 70);
        b.switch_mode(find(&b, OPERATOR), 1).unwrap();
        replay::advance_to(&mut b, 230);
        let (records, buffs) = (b.trace().unwrap(), replay::buffs(&b));
        let on = records.iter().find_map(|r| match r.event {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } if buffs[&buff].1 == "spot_t_1" => Some((r.frame, buff)),
            _ => None,
        });
        let (start, first) = on.unwrap();
        let off = records.iter().find_map(|r| match r.event {
            Event::BuffOff { buff, .. } if buff == first => Some(r.frame),
            _ => None,
        });
        assert_eq!(off, Some(start + ticks), "{board:?}");
    }
    // A missing duration falls back to the value supplied by the casting ability.
    for (prefabs, board) in [(&whole.1, ("prob", 0.2)), (&stripped.1, own)] {
        load(prefabs, &[board]).unwrap();
    }
}

/// B6 of review 1: the search of a heal would ask an ally for the ranged attack of an enemy.
#[test]
fn a_heal_uses_the_secondary_selector_of_its_mode() {
    let load = |preference: i32| {
        let mut r = record("character", SPOT);
        let mut rangers = record("character", RANG);
        let modes = field(component(&mut r, "Torappu.Battle.Character"), "_modes").clone();
        let mode = object(&mut r, modes[1][1].as_i64().unwrap());
        let trigger = field(mode, "_attackTrigger")[1].as_i64().unwrap();
        let host = field(object(&mut r, trigger), "m_GameObject").clone();
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let selector =
            objects.find(|o| o[1] == "Torappu.Battle.AdvancedSelector" && o[2][0] == host);
        let selector = selector.unwrap();
        let id = selector[0].clone();
        *selector = component(&mut rangers, SECONDARY).take();
        (selector[0], selector[2][0]) = (id, host);
        *field(selector, "_targetSide") = json!(1);
        *field(selector, "_postFilter") = json!(3);
        *field(selector, "_secondaryFilter") = json!(preference);
        edited(&[SLIME], "character", SPOT, &r)
    };
    let (_root, data) = arena(SLIME, |_| {});
    for (preference, field) in [
        (0, None),
        (1, None),
        (
            99,
            Some("_attackTrigger.selector._secondaryFilter: not registered"),
        ),
    ] {
        let (_export, prefabs) = load(preference);
        let mut b = begin(&data, &prefabs, &input(&[BLOCKER]));
        replay::advance_to(&mut b, 70);
        let id = find(&b, OPERATOR);
        let error = b.switch_mode(id, 1).err().map(|e| e.to_string());
        assert_eq!(error.is_some(), field.is_some(), "{error:?}");
        if let (Some(error), Some(field)) = (error, field) {
            assert!(error.contains(field), "{error}");
        }
        replay::advance_to(&mut b, 130);
    }
}

/// The export with Rangers, whose talent asks for the entry `one` with this board.
fn asking(board: &[(&str, f32)]) -> (Root, PrefabData) {
    let mut r = record("character", RANG);
    // Nobody reads its template (2BFC264-70).
    passive(&mut r, &[("one", "no_such_template")]);
    let ability = component(&mut r, PASSIVE);
    *nested(ability, "_buffs.0.loadFromDB") = json!(1);
    let entry = |&(key, value): &(&str, f32)| json!([key, format!("{:08x}", value.to_bits()), ""]);
    *nested(ability, "_buffs.0.blackboard") = board.iter().map(entry).collect();
    edited(&[WIZARD], "character", RANG, &r)
}

/// The entry `one` of buff_table.json: that of a break without an end, but for these fields. The entry
/// beside it is broken, of which nobody hears.
fn entries(fields: Value) -> Value {
    let real = read(&format!("data/{BUFFS}"))["ep_break_water"].take();
    let mut one = real.clone();
    one["buffKey"] = json!("one");
    one["templateKey"] = json!("evade");
    one["lifeTimeType"] = json!(2);
    let own = one.as_object_mut().unwrap();
    own.extend(fields.as_object().unwrap().clone());
    let mut other = real;
    other["lifeTimeType"] = json!(258);
    json!({ "one": one, "other": other })
}

fn pays(key: &str) -> Value {
    json!({
        "$type": "Torappu.Battle.Action.Nodes+ModifyCost, Assembly-CSharp",
        "_sourceType": "BUFF_OWNER",
        "_forceToDisplayNumber": false,
        "_forceToDisplayNegativeNumber": false,
        "_blackboardKey": key,
    })
}

fn listed(fields: Value, events: Value) -> (Root, GameData) {
    let (root, _) = duel(WIZARD, 10, RANG, &[]);
    std::fs::write(root.0.join(BUFFS), entries(fields).to_string()).unwrap();
    let data = act(&root, "evade", &events.to_string());
    (root, data)
}

/// 2BFBF70 and 4351760: the board of the request goes into that of the copy, and replaces what has the same
/// key in any case.
#[test]
fn the_board_of_a_request_wins_over_that_of_the_entry() {
    let board = json!([
        { "key": "pay", "value": 3. },
        { "key": "own", "value": 5. },
    ]);
    let events = json!({ "ON_BUFF_START": [pays("pay"), pays("own"), pays("more")] });
    let (_root, data) = listed(json!({ "blackboard": board }), events);
    let (_export, prefabs) = asking(&[("PAY", 7.), ("more", 11.)]);
    let mut b = begin(&data, &prefabs, &bait(RANG));
    replay::advance_to(&mut b, 20);
    assert_eq!(buffs(&b)[0].3, "one");
    let rows = b.trace().unwrap().iter();
    let paid = rows.filter_map(|r| match r.event {
        Event::CostMod { delta, .. } if delta > 0 => Some(delta),
        _ => None,
    });
    assert_eq!(paid.collect::<Vec<_>>(), [7, 5, 11]);
}

/// 4354A7C leaves `remainingTimeKey` out of the copy of an entry, so `buff_remaining_time` counts in its place.
#[test]
fn the_copy_of_an_entry_forgets_its_key_of_the_remaining_time() {
    let ends = |board: &[(&str, f32)]| {
        let (_root, data) = listed(json!({ "remainingTimeKey": "left" }), json!({}));
        let (_export, prefabs) = asking(board);
        let mut b = begin(&data, &prefabs, &bait(RANG));
        replay::advance_to(&mut b, 100);
        let mut rows = b.trace().unwrap().iter();
        rows.find(|r| matches!(r.event, Event::BuffOff { .. }))
            .map(|r| r.frame)
    };
    assert_eq!(ends(&[("left", 1.)]), None);
    assert_eq!(ends(&[("buff_remaining_time", 1.)]), Some(32));
}

/// Without an entry native throws as it adds the buff (27B7400). A number that no member of its enum has is
/// bad data, as in any other BuffData.
#[test]
fn a_request_without_a_good_entry_is_refused() {
    let (root, data) = listed(json!({ "lifeTimeType": 258 }), json!({}));
    let (_export, prefabs) = asking(&[]);
    let place = format!("{RANG}.talents[0].candidates[0] {BUFFS} one");
    let error = refusal(&data, &prefabs);
    let rule = "require IMMEDIATELY, LIMITED or INFINITY";
    let expected = format!("{place}.lifeTimeType: {rule}");
    assert!(error.contains(&expected), "{expected}\n{error}");
    std::fs::write(root.0.join(BUFFS), "{}").unwrap();
    let error = refusal(&root.data(), &prefabs);
    let expected = format!("{place}: require an entry with this key");
    assert!(error.contains(&expected), "{expected}\n{error}");
}

/// The shipped row of WATER: its buff comes from buff_table.json for the 10 seconds of an operator, and
/// brings that of an operator, which ends with it (27C746C).
#[test]
fn the_break_of_an_element_brings_the_buffs_of_the_tables() {
    let (root, _) = duel(WIZARD, 10, RANG, &[("value", 1000.)]);
    // A runtime element lookup can address every row. This fixture implements the water row only.
    let rows = json!({ "WATER": shipped(BREAKS, "WATER") });
    std::fs::write(root.0.join(BREAKS), rows.to_string()).unwrap();
    // Of the shipped templates the nodes that have a part: for an operator they do as the others would.
    let file = root.0.join(TEMPLATES);
    let mut table = read(file.to_str().unwrap());
    for key in ["ep_break_water", "ep_break_water_char"] {
        table[key] = shipped(TEMPLATES, key);
    }
    let start = "eventToActions";
    let first = &mut table["ep_break_water"][start]["ON_BUFF_START"];
    *first = json!([first[0]["_succeedNodes"][0]["_succeedNodes"][0]]);
    let then = &mut table["ep_break_water_char"][start]["ON_BUFF_START"];
    *then = json!([then[1]]);
    std::fs::write(&file, table.to_string()).unwrap();
    let hurts = json!({ "ON_BUFF_START": [{
        "$type": "Torappu.Battle.Action.Nodes+ApplyFixedElementDamage, Assembly-CSharp",
        "_elementType": "WATER",
        "_sourceType": "BUFF_OWNER",
        "_targetType": "BUFF_OWNER",
        "_damageValueKey": "value",
        "_damageScaleKey": "",
        "_allowNoSourceDamage": false,
        "_isEnvDamage": false,
        "_calculateDamage": false,
    }] });
    let data = act(&root, "evade", &hurts.to_string());
    let (_export, prefabs) = with_passive(RANG, "one", "evade");
    let mut b = begin(&data, &prefabs, &bait(RANG));
    replay::advance_to(&mut b, 400);
    // Each is written after those that its start brings.
    let mut on = buffs(&b);
    on.sort_by_key(|on| on.1);
    let keys: Vec<_> = on.iter().map(|on| on.3).collect();
    let expected = [
        "one",
        "ep_break_water",
        "ep_break_water_char",
        "ep_water_def_down",
    ];
    assert_eq!(keys, expected);
    let rows = b.trace().unwrap().iter();
    let off = rows.filter_map(|r| match r.event {
        Event::BuffOff { buff, .. } => Some((buff, r.frame)),
        _ => None,
    });
    assert_eq!(off.collect::<Vec<_>>(), [(on[1].1, 303), (on[2].1, 303)]);
}
