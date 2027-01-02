//! Specter with her modules, and the global aura of the later levels, which reaches every operator
//! with the tag `abyssal`. No other exported operator has that tag, so the others here are given it:
//! what happens to them follows the listing, and only she is in a capture.
use crate::common::{
    CHARS, DB, ID, MODULE_LEVELS, MODULES, PREFABS, Root, SABER, SKILLS, SLIME, TEMPLATES, replay,
};
use crate::members::{BOOTS, CROISSANT};
use crate::operators;
use crate::skills::{component, nested};
use crate::slots::{Deploy, SPOT, input};
use crate::unit_modes::{edited, read, record};
use arknights_sim::engine::{BattleController, Buff, Flag};
use arknights_sim::stage::{GameData, Input, Member, Module, Operation, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

const SPECTER: &str = "char_143_ghost";
const RANG: &str = "char_503_rang";
const BUBBLE: &str = "char_381_bubble";
const MODULE: &str = "uniequip_002_ghost";
const BADGE: &str = "uniequip_001_ghost";
const PART: &str = "ghost_equip_1_2_p2";
const AURA: &str = "ghost_t_2[e_002]";
const TRAIT: &str = "ghost_trait[e_002]";
const TALENT_CLASS: &str = "Torappu.Battle.Talent";
const AURA_CLASS: &str = "Torappu.Battle.Abilities.GlobalAuraAbility";
const VALIDATOR: &str = "Torappu.Battle.FilterGroupTagTargetValidator";
/// 1.05 and 1.03 as raw FP (94-p56c #1050673, 95-p56d #1381656).
const M3: i64 = 4509715456;
const M2: i64 = 4423816192;

/// Rangers have the tag as their group and Spot as the team of a `subPower`; Bubble and Croissant have
/// none. Everyone can come back after a second.
static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let table = |file: &str| read(&format!("data/gamedata/{file}"));
    let mut cut = operators::FIXTURE.clone();
    let (characters, skills) = (table(CHARS), table(SKILLS));
    for id in [SPECTER, CROISSANT, RANG, SPOT, BUBBLE] {
        cut[CHARS][id] = characters[id].clone();
        for phase in cut[CHARS][id]["phases"].as_array_mut().unwrap() {
            for frame in phase["attributesKeyFrames"].as_array_mut().unwrap() {
                frame["data"]["respawnTime"] = json!(1);
                frame["data"]["cost"] = json!(1);
            }
        }
        for slot in characters[id]["skills"].as_array().unwrap() {
            let skill = slot["skillId"].as_str().unwrap();
            cut[SKILLS][skill] = skills[skill].clone();
        }
    }
    // That of the row itself nobody reads (2BD9188-B8).
    cut[CHARS][RANG]["mainPower"]["groupId"] = json!("abyssal");
    cut[CHARS][SPOT]["subPower"] =
        json!([{"nationId": null, "groupId": null, "teamId": "abyssal"}]);
    let (modules, levels) = (table(MODULES), table(MODULE_LEVELS));
    for id in [MODULE, BADGE, BOOTS] {
        cut[MODULES]["equipDict"][id] = modules["equipDict"][id].clone();
        cut[MODULE_LEVELS][id] = levels[id].clone();
    }
    cut[MODULE_LEVELS].as_object_mut().unwrap().remove(BADGE);
    cut
});

/// Specters are in E2 L50 with their module at `level`.
fn squad(units: &[Deploy<'_>], level: i32) -> Input {
    let mut input = input(units);
    for member in input.squad.iter_mut().filter(|m| m.character == SPECTER) {
        (member.phase, member.level) = (2, 50);
        let id = MODULE.into();
        member.module = Some(Module { id, level });
    }
    input
}

/// Repeats the operation `of` as `op` at `frame`.
fn then(input: &mut Input, of: usize, ops: &[(u32, u8)]) {
    for &(frame, op) in ops {
        let stamp = (frame as f32 / 30.).to_bits();
        let operation = Operation {
            stamp,
            op,
            ..input.operations[of]
        };
        input.operations.push(operation);
    }
    input.operations.sort_by_key(|operation| operation.stamp);
}

fn start(cut: &Value, input: &Input, prefabs: &PrefabData) -> BattleController {
    let run = operators::run(cut, input, prefabs).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

/// Enemies that live through many hits.
fn tough(cut: &mut Value) {
    for enemy in cut[DB]["enemies"].as_array_mut().unwrap() {
        let data = &mut enemy["value"][0]["enemyData"];
        data["attributes"]["maxHp"]["m_value"] = json!(100_000);
    }
}

/// The card of each operator by its UID.
fn cards(b: &BattleController) -> Vec<(u32, u32)> {
    let records = b.trace().unwrap().iter();
    let card = records.filter_map(|r| match r.event {
        Event::Deploy { uid, card, .. } => Some((uid, card)),
        _ => None,
    });
    card.collect()
}

/// The buffs that come and go, by the cards of their unit and source.
fn story(b: &BattleController) -> Vec<(u32, String)> {
    let cards = cards(b);
    let card = |uid: u32| cards.iter().find(|c| c.0 == uid).unwrap().1;
    let buffs = replay::buffs(b);
    let mut story = Vec::new();
    for r in b.trace().unwrap() {
        let (word, uid, buff) = match r.event {
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } => ("", uid, buff),
            Event::BuffOff { uid, buff } => ("no ", uid, buff),
            _ => continue,
        };
        let (source, key) = buffs[&buff];
        let name = format!("{word}{key} on {} by {}", card(uid), card(source));
        story.push((r.frame, name));
    }
    story
}

/// The amounts of the hits of `card` that leave HP, before and after what scales them.
fn hits(b: &BattleController, card: u32, from: u32) -> Vec<(i64, i64)> {
    let cards = cards(b);
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= from);
    // The last write of each unit: that of a hit stands before its row.
    let mut left = BTreeMap::new();
    let hit = records.filter_map(|r| match r.event {
        Event::Hp { uid, after, .. } => {
            left.insert(uid, after);
            None
        }
        Event::Modify {
            uid,
            source,
            target_type: 0,
            amount,
            real,
            ..
        } if cards.contains(&(source, card)) && left.get(&uid) != Some(&0) => Some((amount, -real)),
        _ => None,
    });
    hit.collect()
}

fn scaled(amount: i64, by: i64) -> i64 {
    ((i128::from(amount) * i128::from(by)) >> 32) as i64
}

#[test]
fn every_build_of_specter_loads_with_the_buffs_of_its_module() {
    let root = Root::write(&FIXTURE);
    let data = GameData::open(&root.0).unwrap();
    let mut builds = 0;
    for (phase, top) in [(0, 50), (1, 70), (2, 80)] {
        for level in [1, 50, top] {
            let advanced = phase == 2 && level >= 50;
            for module in 0..if advanced { 5 } else { 2 } {
                for potential in 0..=5 {
                    for skill in -1..=i32::from(phase > 0) {
                        let ranks = match (skill, phase) {
                            (-1, _) => 0..=0,
                            (_, 0) => 1..=4,
                            (_, 1) => 1..=7,
                            _ => 1..=10,
                        };
                        for rank in ranks {
                            let mut input = input(&[(SPECTER, 1, (3, 5), 1)]);
                            let member = &mut input.squad[0];
                            (member.phase, member.level) = (phase, level);
                            member.potential = potential;
                            (member.skill, member.skill_level) = (skill, rank);
                            member.module = match module {
                                0 => None,
                                1 => Some((BADGE, 1)),
                                n => Some((MODULE, n - 1)),
                            }
                            .map(|(id, level)| Module {
                                id: id.into(),
                                level,
                            });
                            let loaded = Run::load(&data, ID, &PREFABS, &input);
                            let error = loaded.err().map(|e| e.to_string());
                            assert_eq!(error, None, "{:?}", input.squad[0]);
                            builds += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(
        builds,
        3 * 2 * 6 * 5 + 3 * 2 * 6 * 15 + (2 + 5 + 5) * 6 * 21
    );

    // The aura of level 2 comes with the birth, between her talent and the trait (95-p56d #1381636-60).
    let own = |key: &str| (1, format!("{key} on 1 by 1"));
    for (level, expected) in [
        (1, vec![own("ghost_t_1"), own(TRAIT)]),
        (2, vec![own("ghost_t_1"), own(AURA), own(TRAIT)]),
        (3, vec![own("ghost_t_1"), own(AURA), own(TRAIT)]),
    ] {
        let mut b = start(
            &FIXTURE,
            &squad(&[(SPECTER, 1, (3, 5), 1)], level),
            &PREFABS,
        );
        replay::advance_to(&mut b, 2);
        assert_eq!(story(&b), expected, "{level}");
    }
}

/// 95-p56d #1381607.
#[test]
fn the_second_level_of_the_module_has_the_panel_of_the_capture() {
    let mut input = squad(&[(SPECTER, 1, (3, 5), 1)], 2);
    input.squad[0].favor = 50;
    let mut b = start(&FIXTURE, &input, &PREFABS);
    replay::advance_to(&mut b, 2);
    let mut records = b.trace().unwrap().iter();
    let base = records.find_map(|r| match &r.event {
        Event::Init { slots, .. } => Some(slots.0),
        _ => None,
    });
    assert_eq!(base.unwrap()[..3], [2380 << 32, 791 << 32, 373 << 32]);
}

/// GlobalAuraAbility: DoAttach reaches those on the field in their order (307D898-8F8), before the
/// talents behind it; ON_UNIT_BORN each that comes, herself too (307F804); DoDetach takes everything
/// back in the order in which it was given (307E690-758).
#[test]
fn a_global_aura_reaches_everyone_with_its_tag_as_long_as_its_operator_stays() {
    let units = [
        (RANG, 1, (4, 7), 3),
        (BUBBLE, 2, (3, 6), 1),
        (SPECTER, 10, (3, 5), 1),
        (SPOT, 20, (3, 4), 1),
    ];
    let mut input = squad(&units, 3);
    then(&mut input, 0, &[(40, 1), (80, 0)]);
    then(&mut input, 2, &[(100, 1)]);
    // Without her nobody gets anything.
    then(&mut input, 0, &[(110, 1), (150, 0)]);
    let mut b = start(&FIXTURE, &input, &PREFABS);
    replay::advance_to(&mut b, 160);
    let aura = |card| format!("{AURA} on {card} by 3");
    let no = |text: String| format!("no {text}");
    let own = |key: &str| format!("{key} on 3 by 3");
    assert_eq!(
        story(&b),
        [
            (10, aura(1)),
            (10, own("ghost_t_1")),
            (10, aura(3)),
            (10, own(TRAIT)),
            (20, aura(4)),
            (40, no(aura(1))),
            (80, aura(1)),
            (100, no(own("ghost_t_1"))),
            (100, no(aura(3))),
            (100, no(own(TRAIT))),
            (100, no(aura(4))),
            (100, no(aura(1))),
        ]
    );
}

/// For a target of its own side the validator skips isTargetFree (2B25650), but not isAllyTargetFree
/// (2B2573C).
#[test]
fn a_global_aura_reaches_an_invincible_ally_and_none_that_is_free_from_allies() {
    let units = [(RANG, 1, (4, 7), 3), (SPECTER, 10, (3, 5), 1)];
    let mut b = start(&FIXTURE, &squad(&units, 3), &PREFABS);
    replay::advance_to(&mut b, 5);
    let rangers = b.operators().next().unwrap().0;
    for (flag, reached) in [(Flag::Invincible, true), (Flag::AllyTargetFree, false)] {
        let mut b = b.clone();
        let free = Buff {
            key: "free".into(),
            lifetime: None,
            modifiers: Vec::new(),
            flags: vec![flag],
        };
        b.add_buff(rangers, Some(rangers), free).unwrap();
        replay::advance_to(&mut b, 12);
        let mut expected = vec![
            (5, "free on 1 by 1".into()),
            (10, format!("{AURA} on 1 by 2")),
            (10, "ghost_t_1 on 2 by 2".into()),
            (10, format!("{AURA} on 2 by 2")),
            (10, format!("{TRAIT} on 2 by 2")),
        ];
        expected.retain(|(_, row)| reached || !row.ends_with("on 1 by 2"));
        assert_eq!(story(&b), expected);
    }
}

/// The detached ability no longer listens (307DE98-EA8), though the dead one is still an object.
#[test]
fn a_dead_operator_gives_its_global_aura_to_no_one() {
    let mut cut = FIXTURE.clone();
    tough(&mut cut);
    for enemy in cut[DB]["enemies"].as_array_mut().unwrap() {
        let data = &mut enemy["value"][0]["enemyData"];
        data["attributes"]["atk"]["m_value"] = json!(10_000);
    }
    let fallen = |b: &BattleController| {
        let mut rows = b.trace().unwrap().iter();
        let row = rows.find(
            |r| matches!(&r.event, Event::Log { log_type: 3, source, .. } if source.kind == 1),
        );
        row.map(|r| r.frame)
    };
    let specter = (SPECTER, 1, (3, 5), 1);
    let mut b = start(&cut, &squad(&[specter], 3), &PREFABS);
    replay::advance_to(&mut b, 400);
    let dead = fallen(&b).unwrap();
    let units = [specter, (RANG, dead + 1, (4, 7), 3)];
    let mut b = start(&cut, &squad(&units, 3), &PREFABS);
    replay::advance_to(&mut b, dead + 35);
    assert_eq!((fallen(&b), b.operators().count()), (Some(dead), 1));
    let given = story(&b).into_iter().filter(|(frame, _)| *frame > dead);
    assert_eq!(given.collect::<Vec<_>>(), []);
}

/// Each ability knows alone whom it has entered (AuraAbility +188, GlobalAuraAbility 307F3DC).
#[test]
fn a_global_aura_leaves_the_entries_of_the_aura_of_its_operator_alone() {
    let (cut, _export, prefabs) = borrowed(1.05);
    let mut input = input(&[(RANG, 1, (4, 5), 3), (CROISSANT, 2, (3, 5), 1)]);
    borrow_part(&mut input.squad[1]);
    let mut b = start(&cut, &input, &prefabs);
    replay::advance_to(&mut b, 5);
    let croissant = b.operators().nth(1).unwrap().0;
    assert_eq!(b.switch_mode(croissant, 1).ok(), Some(true));
    replay::advance_to(&mut b, 8);
    let mut given = story(&b);
    given.retain(|(_, s)| s.ends_with(" on 1 by 2"));
    let local = "moeshd_t_1[aura] on 1 by 2";
    let expected = [
        (2, format!("{AURA} on 1 by 2")),
        (2, local.into()),
        (5, format!("no {AURA} on 1 by 2")),
        (5, format!("no {local}")),
        (5, format!("{AURA} on 1 by 2")),
        (6, local.into()),
    ];
    assert_eq!(given, expected);
}

/// Shots of Rangers and strikes and the skill of Croissant, who has the tag here.
#[test]
fn a_shot_a_strike_and_a_skill_of_another_operator_are_scaled_after_the_defence() {
    let mut cut = FIXTURE.clone();
    tough(&mut cut);
    cut[CHARS][CROISSANT]["mainPower"]["nationId"] = json!("abyssal");
    for level in cut[SKILLS]["skchr_moeshd_2"]["levels"]
        .as_array_mut()
        .unwrap()
    {
        (level["spData"]["spCost"], level["spData"]["initSp"]) = (json!(1), json!(1));
    }
    let units = [
        (CROISSANT, 1, (3, 5), 1),
        (RANG, 2, (4, 7), 3),
        (SPECTER, 3, (3, 6), 1),
    ];
    let mut input = squad(&units, 3);
    let croissant = &mut input.squad[0];
    croissant.phase = 1;
    (croissant.skill, croissant.skill_level) = (1, 1);
    // Amid her strikes.
    then(&mut input, 0, &[(1238, 2)]);
    for (level, scale) in [(3, M3), (2, M2), (1, 1 << 32)] {
        input.squad[2].module.as_mut().unwrap().level = level;
        let mut b = start(&cut, &input, &PREFABS);
        replay::advance_to(&mut b, 1500);
        for (card, least) in [(1, 2), (2, 1)] {
            let hits = hits(&b, card, 3);
            let amounts: BTreeSet<_> = hits.iter().map(|hit| hit.0).collect();
            assert!(amounts.len() >= least, "{card}: {amounts:?}");
            for (amount, loss) in hits {
                assert_eq!(loss, scaled(amount, scale), "{level} {card}");
            }
        }
    }
}

/// The key has one group on a unit (274CB74): the first buff acts and hands over to the other.
#[test]
fn two_auras_act_once_by_the_higher_scale() {
    let units = [
        (RANG, 1, (4, 7), 3),
        (SPECTER, 2, (3, 5), 1),
        (CROISSANT, 3, (3, 6), 1),
    ];
    let mut input = squad(&units, 3);
    borrow_part(&mut input.squad[2]);
    let (mut cut, _export, prefabs) = borrowed(1.05);
    tough(&mut cut);
    cut[CHARS][CROISSANT]["mainPower"]["nationId"] = json!("abyssal");
    then(&mut input, 1, &[(700, 1)]);
    let mut b = start(&cut, &input, &prefabs);
    replay::advance_to(&mut b, 1500);
    let given = story(&b).into_iter().filter(|(_, s)| s.starts_with(AURA));
    let given: Vec<_> = given.map(|(_, s)| s[AURA.len()..].to_owned()).collect();
    // Those that listen hear of a birth in the order in which they came.
    let expected = [
        " on 1 by 2",
        " on 2 by 2",
        " on 1 by 3",
        " on 2 by 3",
        " on 3 by 2",
        " on 3 by 3",
    ];
    assert_eq!(given, expected);
    for from in [0, 700] {
        let hits = hits(&b, 1, from);
        assert!(!hits.is_empty());
        assert!(
            hits.iter()
                .all(|&(amount, loss)| loss == scaled(amount, M3))
        );
    }

    let (mut cut, _export, prefabs) = borrowed(1.03);
    cut[CHARS][CROISSANT]["mainPower"]["nationId"] = json!("abyssal");
    tough(&mut cut);
    let mut b = start(&cut, &input, &prefabs);
    replay::advance_to(&mut b, 1500);
    let (both, one) = (hits(&b, 1, 0), hits(&b, 1, 700));
    let both = &both[..both.len() - one.len()];
    assert!(!both.is_empty() && !one.is_empty());
    let by =
        |hits: &[(i64, i64)], scale| hits.iter().all(|&(all, loss)| loss == scaled(all, scale));
    assert!(by(both, M3) && by(&one, M2));
}

/// [`FIXTURE`] and the export with the part at `scale` on a module of Croissant, as another talent.
fn borrowed(scale: f32) -> (Value, Root, PrefabData) {
    let mut cut = FIXTURE.clone();
    let mut part = cut[MODULE_LEVELS][MODULE]["phases"][2]["parts"][1].clone();
    let candidate = &mut part["addOrOverrideTalentDataBundle"]["candidates"][0];
    candidate["prefabKey"] = json!("9");
    candidate["blackboard"][0]["value"] = json!(scale);
    part["resKey"] = json!(PART);
    cut[MODULE_LEVELS][BOOTS]["phases"][0]["parts"] = json!([part]);
    let mut r = record("module", PART);
    *nested(component(&mut r, TALENT_CLASS), "_overwriteTalentKey") = json!("9");
    let (export, prefabs) = edited(&[SABER, SLIME], "module", PART, &r);
    (cut, export, prefabs)
}

/// Croissant in E2 L50 with the module of [`borrowed`].
fn borrow_part(member: &mut Member) {
    (member.phase, member.level) = (2, 50);
    let id = BOOTS.into();
    member.module = Some(Module { id, level: 1 });
}

/// 2FDBD5C builds keys only. A switch detaches the old mode (2BCBF48) and attaches the new one (2BCBDC4).
#[test]
fn a_global_aura_of_a_mode_is_reattached_on_each_switch() {
    let (cut, _export, prefabs) = borrowed(1.05);
    let mut input = input(&[(RANG, 1, (4, 7), 3), (CROISSANT, 2, (3, 5), 1)]);
    borrow_part(&mut input.squad[1]);
    then(&mut input, 1, &[(20, 1)]);
    let mut b = start(&cut, &input, &prefabs);
    replay::advance_to(&mut b, 10);
    let croissant = b.operators().nth(1).unwrap().0;
    assert_eq!(b.switch_mode(croissant, 1).ok(), Some(true));
    assert_eq!(b.switch_mode(croissant, 0).ok(), Some(true));
    let aura = format!("{AURA} on 1 by 2");
    let of_aura = |b: &BattleController| {
        let story = story(b).into_iter();
        story
            .filter(|(_, s)| s.ends_with(&aura))
            .map(|s| s.0)
            .collect::<Vec<_>>()
    };
    assert_eq!(of_aura(&b), [2, 10, 10, 10, 10]);
    replay::advance_to(&mut b, 21);
    assert_eq!(of_aura(&b), [2, 10, 10, 10, 10, 20]);
}

#[test]
fn a_shared_module_prefab_attaches_its_aura_as_a_talent_then_as_a_trait() {
    let input = squad(&[(RANG, 1, (4, 7), 3), (SPECTER, 2, (3, 5), 1)], 2);
    let mut cut = FIXTURE.clone();
    cut[MODULE_LEVELS][MODULE]["phases"][1]["parts"][0]["resKey"] = json!(PART);
    let mut b = start(&cut, &input, &PREFABS);
    replay::advance_to(&mut b, 3);
    // The talent hears Specter's birth (2BCFAA4); the trait then visits both units (2B69A3C, 307D898).
    let aura = |card| (2, format!("{AURA} on {card} by 2"));
    assert_eq!(
        story(&b),
        [
            aura(1),
            (2, "ghost_t_1 on 2 by 2".into()),
            aura(2),
            aura(1),
            aura(2),
        ]
    );

    // Only the trait requests the edited prefab. Its root Talent cannot replace the Ability (29FDF30).
    cut[MODULE_LEVELS][MODULE]["phases"][1]["parts"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    let mut r = record("module", PART);
    let id = component(&mut r, AURA_CLASS)[0].clone();
    r.as_array_mut().unwrap().retain(|row| row[0] != id);
    r[0][2][0]
        .as_array_mut()
        .unwrap()
        .retain(|pair| pair[0][1] != id);
    let (_export, prefabs) = edited(&[SABER, SLIME], "module", PART, &r);
    let error = operators::run(&cut, &input, &prefabs).err().unwrap();
    let path = format!("{MODULE}.phases[1].parts[0].resKey: require a trait");
    assert!(error.contains(&path), "{path}\n{error}");
}

#[test]
fn equipment_keys_and_payloads_are_validated_independently() {
    let input = squad(&[(SPECTER, 1, (3, 5), 1)], 2);
    let path = format!("{MODULE}.phases[1].parts[1].resKey {PART}");
    for (class, name, value, refused) in [
        (
            TALENT_CLASS,
            "_defaultModeIndex",
            json!(0),
            "Talent._defaultModeIndex",
        ),
        (
            TALENT_CLASS,
            "_scaleCertainMode",
            json!(1),
            "Talent._scaleCertainMode",
        ),
        (TALENT_CLASS, "_overwriteTalentKey", json!("3"), "key"),
        (TALENT_CLASS, "_overwriteTalentKey", json!("1"), "key"),
        (
            AURA_CLASS,
            "_selfOption",
            json!(2),
            "GlobalAuraAbility._selfOption",
        ),
        (
            AURA_CLASS,
            "_forceTick",
            json!(1),
            "GlobalAuraAbility._forceTick",
        ),
        (
            AURA_CLASS,
            "_removeBuffWhenAbilityDetached",
            json!(0),
            "GlobalAuraAbility._removeBuffWhenAbilityDetached",
        ),
        (
            AURA_CLASS,
            "_buffs.0.attributes.attributeModifiers",
            json!([[1, 0, "00000000", 1, 0]]),
            "GlobalAuraAbility._buffs[0].attributes.attributeModifiers",
        ),
        (
            VALIDATOR,
            "_targetOptions.targetSide",
            json!(2),
            "FilterGroupTagTargetValidator._targetOptions.targetSide",
        ),
        (
            VALIDATOR,
            "_tags",
            json!([1]),
            "FilterGroupTagTargetValidator._tags",
        ),
    ] {
        let matches_talent = name == "_overwriteTalentKey" && value == "1";
        let mut r = record("module", PART);
        *nested(component(&mut r, class), name) = value;
        let (_export, prefabs) = edited(&[SABER, SLIME], "module", PART, &r);
        if name == "_overwriteTalentKey" {
            // 2B6D318 uses the key of the component, even if another component already used it.
            let mut b = start(&FIXTURE, &input, &prefabs);
            replay::advance_to(&mut b, 2);
            let mut keys = vec!["ghost_t_1"];
            if matches_talent {
                keys.push(AURA);
            }
            keys.push(TRAIT);
            let expected: Vec<_> = keys
                .iter()
                .map(|key| (1, format!("{key} on 1 by 1")))
                .collect();
            assert_eq!(story(&b), expected);
            continue;
        }
        let error = operators::run(&FIXTURE, &input, &prefabs).err();
        if class == AURA_CLASS
            || matches!(
                name,
                "_scaleCertainMode" | "_defaultModeIndex" | "_targetOptions.targetSide"
            )
        {
            assert_eq!(error, None, "{name}");
            continue;
        }
        let error = error.unwrap_or_else(|| panic!("{name} accepted"));
        assert!(
            error.contains(name.rsplit('.').next().unwrap()),
            "{refused}\n{error}"
        );
    }

    let parts = format!("/{MODULE}/phases/1/parts");
    let bundle = "addOrOverrideTalentDataBundle";
    let candidate = format!("1/{bundle}/candidates/0");
    let own = format!("{MODULE}.phases[1].parts[1]");
    for (pointer, value, refused) in [
        (
            format!("{candidate}/unlockCondition/level"),
            json!(51),
            format!("{own}.{bundle}"),
        ),
        (
            format!("{candidate}/rangeId"),
            json!("1-1"),
            "rangeId".into(),
        ),
        (
            format!("{candidate}/blackboard/0/key"),
            json!("attack@x"),
            format!("{path} blackboard"),
        ),
        (
            "1/resKey".into(),
            json!("ghost_equip_1_2_p1"),
            format!("{own}.resKey"),
        ),
        (
            "1/resKey".into(),
            json!("ghost_equip_9"),
            format!("{own}.resKey"),
        ),
    ] {
        let mut cut = FIXTURE.clone();
        *cut[MODULE_LEVELS]
            .pointer_mut(&format!("{parts}/{pointer}"))
            .unwrap() = value;
        let error = operators::run(&cut, &input, &PREFABS).err();
        if !pointer.ends_with("resKey") {
            assert_eq!(error, None, "{pointer}");
            continue;
        }
        let error = error.unwrap_or_else(|| panic!("{pointer} accepted"));
        assert!(
            error.contains(&format!("{refused}: require")),
            "{refused}\n{error}"
        );
    }
    let mut cut = FIXTURE.clone();
    let list = cut[MODULE_LEVELS].pointer_mut(&parts).unwrap();
    let second = list[1].clone();
    list.as_array_mut().unwrap().push(second);
    operators::run(&cut, &input, &PREFABS).unwrap();
}

#[test]
fn a_template_of_her_module_that_no_run_executes_is_refused_by_its_field() {
    let input = squad(&[(SPECTER, 1, (3, 5), 1)], 2);
    let attacker = "attacker_trait[e_002]";
    let (calculate, output) = ("ON_CALCULATE_DAMAGE", "ON_OUTPUT_DAMAGE");
    for (template, event, node, field, value) in [
        (AURA, output, 0, "_filterApplyWay", json!(true)),
        (AURA, output, 0, "_filterModifierKey", json!(true)),
        (attacker, calculate, 0, "_targetType", json!("NOBODY")),
        (
            attacker,
            calculate,
            0,
            "_checkBlockedBySourceToken",
            json!(true),
        ),
        (attacker, calculate, 1, "_filterApplyWay", json!(true)),
    ] {
        let mut cut = FIXTURE.clone();
        cut[TEMPLATES][template]["eventToActions"][event][node][field] = value;
        let error = operators::run(&cut, &input, &PREFABS).err();
        // CheckBlocked 2B5AB7C also checks the units paired to the source.
        if matches!(
            field,
            "_filterApplyWay" | "_filterModifierKey" | "_checkBlockedBySourceToken"
        ) {
            assert_eq!(error, None, "{field}");
            continue;
        }
        let error = error.unwrap_or_else(|| panic!("{field} accepted"));
        let expected =
            format!("template {template}.eventToActions.{event}[{node}].{field}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}
