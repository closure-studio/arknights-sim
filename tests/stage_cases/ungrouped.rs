//! What stands below an ability group, each on a copy of the record without the group. The whole records
//! are in [`whole`].
use crate::common::{DB, ID, LEVEL, Root, SABER, SKILLS, SLIME, replay};
use crate::modes::{add, object};
use crate::skills::{component, nested};
use crate::slots::{arena, input};
use crate::stun::find;
use crate::unit_modes::{edited, exported, field, mode0, read, record};
use arknights_sim::engine::{BattleController, Buff, Flag, Fp};
use arknights_sim::stage::{GameData, Input, Operation, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::sync::Arc;

mod kazemaru;
mod whole;

const TODDIFONS: &str = "char_363_toddi";
const SWITCH: &str = "skchr_toddi_1";
const GROUP: &str = "Torappu.Battle.Abilities.AbilityParallelGroup";
const ACTIVE: &str = "Torappu.Battle.Abilities.ActiveBuffAbility";
const TO_TARGET: &str = "Torappu.Battle.Abilities.AnimatedActionToTargetAbility";
const RANGED: &str = "Torappu.Battle.Abilities.RangedAttack";
const FILTER: &str = "Torappu.Battle.SecondaryFilterAdvancedSelector";
const GOPRO: &str = "enemy_1000_gopro";

/// Takes the first component that `is` accepts out of the record.
fn take(record: &mut Value, is: impl Fn(&Value) -> bool) -> Value {
    let mut objects = record.as_array().unwrap().iter();
    let taken = objects.find(|o| is(o)).unwrap().clone();
    let mut owner = taken.clone();
    let owner = field(&mut owner, "m_GameObject")[1].as_i64().unwrap();
    let links = object(record, owner)[2][0].as_array_mut().unwrap();
    links.retain(|link| link[0][1] != taken[0]);
    record.as_array_mut().unwrap().retain(|o| *o != taken);
    taken
}

/// Her first skill with SwitchMode alone, on the root as the group was.
fn switch_record(edit: impl Fn(&mut Value)) -> Value {
    let mut r = record("skill", SWITCH);
    let mut take = |class: &str| take(&mut r, |o| o[1] == class);
    let mut group = take(GROUP);
    let root = field(&mut group, "m_GameObject")[1].as_i64().unwrap();
    for class in [TO_TARGET, FILTER, "Torappu.Battle.AutoLoadBoxRange"] {
        take(class);
    }
    let mut switch = take(ACTIVE);
    edit(&mut switch);
    let id = switch[0].as_i64().unwrap();
    add(&mut r, switch, id, root);
    r
}

fn switch_alone(edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    edited(&ENEMIES, "skill", SWITCH, &switch_record(edit))
}

const SECOND: i64 = 1 << 32;
/// What is left of the cooldown of an attack as its next cast starts: the whole period.
const PERIOD: i64 = 10307921920;
const ENEMIES: [&str; 3] = [SLIME, SABER, GOPRO];

/// [`lane`] with a skill of Toddifons that costs 1 SP and starts with it.
fn field_of(edit: impl Fn(&mut [Value], &mut Value)) -> (Root, GameData) {
    lane(SWITCH, |rows, skill| {
        let first = &mut skill["levels"][0];
        (first["spData"]["spCost"], first["spData"]["initSp"]) = (json!(1), json!(1));
        edit(rows, first);
    })
}

/// Each of [`ENEMIES`] creeps from (1,3) to the right, two seconds behind the one before, with the
/// same mass and without defence. `edit` changes the rows of the enemies and that of `skill`.
fn lane(skill: &str, edit: impl Fn(&mut [Value], &mut Value)) -> (Root, GameData) {
    let (root, _) = arena(SLIME, |_| {});
    let at = |file: &str| root.0.join(file).to_str().unwrap().to_owned();
    let mut level = read(&at(LEVEL));
    let route = &mut level["routes"][0];
    route["startPosition"] = json!({ "row": 1, "col": 3 });
    route["checkpoints"][0]["position"] = json!({ "row": 1, "col": 5 });
    let reference = level["enemyDbRefs"][0].take();
    let action = level["waves"][0]["fragments"][0]["actions"][0].take();
    let mut table = read(&format!("data/{DB}"));
    let rows = table["enemies"].as_array_mut().unwrap();
    rows.retain(|row| ENEMIES.contains(&row["key"].as_str().unwrap()));
    rows.sort_by_key(|row| ENEMIES.iter().position(|key| row["key"] == *key));
    let defined = |value: Value| json!({ "m_defined": true, "m_value": value });
    let (mut references, mut spawns) = (Vec::new(), Vec::new());
    for (i, key) in ENEMIES.iter().enumerate() {
        let (mut reference, mut action) = (reference.clone(), action.clone());
        (reference["id"], action["key"]) = (json!(key), json!(key));
        action["preDelay"] = json!(2 * i);
        references.push(reference);
        spawns.push(action);
        let row = &mut rows[i]["value"][0]["enemyData"];
        for (name, value) in [("maxHp", 100_000.), ("def", 0.), ("moveSpeed", 0.1)] {
            row["attributes"][name] = defined(json!(value));
        }
        row["attributes"]["massLevel"] = defined(json!(1));
        row["enemyTags"] = defined(json!([]));
    }
    level["enemyDbRefs"] = json!(references);
    level["waves"][0]["fragments"][0]["actions"] = json!(spawns);
    let mut row = read(&format!("data/{SKILLS}"))[skill].take();
    edit(rows, &mut row);
    for (file, value) in [(LEVEL, level), (DB, table), (SKILLS, json!({ skill: row }))] {
        std::fs::write(at(file), value.to_string()).unwrap();
    }
    let data = GameData::open(&root.0).unwrap();
    (root, data)
}

/// Toddifons beside the way at F1, then `ops` as `(frame, op)`.
fn load(
    data: &GameData,
    prefabs: &PrefabData,
    ops: impl IntoIterator<Item = (u32, u8)>,
) -> Result<Run, String> {
    let input = input(&[(TODDIFONS, 1, (2, 1), 1)]);
    load_with(data, prefabs, input, 1, ops)
}

/// The one operator of `input` with this level of its first skill.
fn load_with(
    data: &GameData,
    prefabs: &PrefabData,
    mut input: Input,
    level: i32,
    ops: impl IntoIterator<Item = (u32, u8)>,
) -> Result<Run, String> {
    (input.squad[0].skill, input.squad[0].skill_level) = (0, level);
    let deploy = input.operations[0];
    let ops = ops.into_iter().map(|(frame, op)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..deploy
    });
    input.operations.extend(ops);
    Run::load(data, ID, prefabs, &input).map_err(|e| e.to_string())
}

fn begin(
    data: &GameData,
    prefabs: &PrefabData,
    ops: impl IntoIterator<Item = (u32, u8)>,
) -> BattleController {
    let run = load(data, prefabs, ops).unwrap_or_else(|e| panic!("{e}"));
    replay::recorded(Arc::new(run), 0)
}

#[track_caller]
fn refused(data: &GameData, prefabs: &PrefabData, field: &str) {
    let error = load(data, prefabs, []).err().unwrap();
    assert!(
        error.contains(&format!("{field}: require")),
        "{field}\n{error}"
    );
}

/// The frame of each event that `word` names.
fn story<T>(b: &BattleController, word: impl Fn(&Event) -> Option<T>) -> Vec<(u32, T)> {
    let records = b.trace().unwrap().iter();
    let story = records.filter_map(|r| Some((r.frame, word(&r.event)?)));
    story.collect()
}

/// A step has 143165440 raw. 600 of them leave 81920 raw of 20 s, and 300 leave 40960 of 10 s, which the
/// timer of the ability takes for none, but not the buff.
#[test]
fn a_cast_that_waits_ends_with_the_lifetime_and_holds_the_sp_until_then() {
    let step = 143165440;
    for (seconds, waits, ends, left, again) in [
        (20, 1, 700, 81920, 731),
        (20, 0, 101, 20 * SECOND - step, 731),
        // The cast alone still affects in the update of F400.
        (10, 1, 400, 40960, 431),
        (10, 0, 101, 10 * SECOND - step, 430),
    ] {
        let (_root, data) = field_of(|_, row| row["duration"] = json!(seconds));
        let (_export, prefabs) = switch_alone(|ability| {
            *field(ability, "_waitForCasting") = json!(waits);
            *field(ability, "_waitForAttackEvent") = json!(1 - waits);
        });
        let mut b = begin(&data, &prefabs, (100..740).map(|frame| (frame, 2)));
        replay::advance_to(&mut b, 740);
        let casts = story(&b, |event| match *event {
            Event::Skill { .. } => Some(None),
            Event::CastEnd {
                reason,
                before,
                after,
                ..
            } if after != PERIOD => Some(Some((reason, before, after))),
            _ => None,
        });
        let after = if waits == 1 { 0 } else { left };
        let expected = [(100, None), (ends, Some((0, left, after))), (again, None)];
        assert_eq!(casts[..3], expected, "{seconds} s, _waitForCasting {waits}");
        let buffs = story(&b, |event| match event {
            Event::BuffOn { key, .. } => Some(key.clone()),
            Event::BuffOff { .. } => Some("off".into()),
            _ => None,
        });
        let over = 101 + 30 * seconds;
        let own = "toddi_s_1[switch]";
        assert_eq!(buffs[..2], [(100, own.into()), (over, "off".into())]);
    }
}

#[test]
fn a_cast_that_waits_ends_with_its_operator() {
    let (_root, data) = field_of(|_, _| {});
    let (_export, prefabs) = switch_alone(|_| {});
    let mut b = begin(&data, &prefabs, [(100, 2), (400, 1)]);
    replay::advance_to(&mut b, 800);
    let ends = story(&b, |event| match *event {
        Event::CastEnd {
            reason,
            before,
            after,
            ..
        } => Some((reason, before, after)),
        _ => None,
    });
    let left = 20 * SECOND - 300 * 143165440;
    // After that of the attack.
    assert_eq!(ends.last(), Some(&(400, (1, left, left))));
}

/// The skill gives `attack@atk_scale` to mode 1 alone, where she launches another projectile.
#[test]
fn the_attack_entries_of_a_skill_scale_the_hits_of_the_mode_that_receives_them() {
    let (_root, data) = field_of(|_, _| {});
    let (_export, prefabs) = switch_alone(|_| {});
    let mut b = begin(&data, &prefabs, [(100, 2)]);
    replay::advance_to(&mut b, 800);
    let shots = story(&b, |event| match event {
        Event::Launch { key, .. } => Some(key.clone()),
        _ => None,
    });
    let hits = story(&b, |event| match *event {
        Event::Damage { amount, .. } => Some(Fp::from_raw(amount)),
        _ => None,
    });
    let atk = Fp::from(427);
    let scaled = atk * Fp::from_float(1.2);
    assert_eq!(shots.len(), hits.len());
    for ((frame, key), (_, hit)) in shots.iter().zip(&hits) {
        let (own, expected) = match frame {
            100..701 => ("projectile_chr_toddi_s1", scaled),
            _ => ("projectile_chr_toddi", atk),
        };
        assert_eq!((&**key, *hit), (own, expected), "F{frame}");
    }
    assert!(shots.first().unwrap().0 < 100 && shots.last().unwrap().0 > 701);
}

const MARK: &str = "skchr_shotst_2";

/// The skill that shoots, with the selector and the buff of MarkOnTarget.
fn mark_by_a_shot(edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    let mut own = record("skill", SWITCH);
    let mut r = record("skill", MARK);
    let fields = component(&mut own, FILTER)[2].as_array().unwrap().clone();
    let selector = component(&mut r, FILTER);
    // Behind the references to its object and its script.
    selector[2].as_array_mut().unwrap()[3..].clone_from_slice(&fields[3..]);
    edit(selector);
    let buffs = field(component(&mut own, TO_TARGET), "_activeBuffs").clone();
    *field(component(&mut r, RANGED), "_activeBuffs") = buffs;
    edited(&ENEMIES, "skill", MARK, &r)
}

/// The keys of whom she reaches from `from` on, with the frames.
fn reached(b: &BattleController, from: u32) -> Vec<(u32, &'static str)> {
    let spawns = story(b, |event| match event {
        Event::Spawn {
            uid, prefab_key, ..
        } => Some((
            *uid,
            *ENEMIES.iter().find(|key| *key == prefab_key).unwrap(),
        )),
        _ => None,
    });
    let reached = story(b, |event| match *event {
        Event::Effect { target, .. } => spawns.iter().find(|s| s.1.0 == target).map(|s| s.1.1),
        _ => None,
    });
    reached.into_iter().filter(|r| r.0 >= from).collect()
}

fn marking(row: &mut Value) {
    row["prefabId"] = json!(MARK);
    let board = row["blackboard"].as_array_mut().unwrap();
    board.retain(|entry| entry["key"] != "attack@atk_scale");
}

fn tag(rows: &mut [Value], enemy: usize, tags: Value) {
    rows[enemy]["value"][0]["enemyData"]["enemyTags"]["m_value"] = tags;
}

/// The nearest to the exit is SLIME, then SABER. All have the same mass, and only the last a tag.
#[test]
fn a_mark_goes_to_the_tag_first_and_draws_the_attacks_while_it_lasts() {
    let (_export, prefabs) = mark_by_a_shot(|_| {});
    // One that has the level by itself is as good, and nearer.
    for (taunt, drawn) in [(0, GOPRO), (1, SLIME)] {
        let (_root, data) = field_of(|rows, row| {
            marking(row);
            tag(rows, 0, json!(null));
            tag(rows, 2, json!(["infection", "sarkaz"]));
            let slime = &mut rows[0]["value"][0]["enemyData"]["attributes"];
            slime["tauntLevel"] = json!({ "m_defined": true, "m_value": taunt });
        });
        let mut b = begin(&data, &prefabs, [(150, 2)]);
        replay::advance_to(&mut b, 950);
        let marks = story(&b, |event| match event {
            Event::BuffOn { key, .. } => Some(key.clone()),
            Event::BuffOff { .. } => Some("off".into()),
            _ => None,
        });
        let own = "toddi_s_1[mark]";
        assert_eq!(marks, [(202, own.into()), (803, "off".into())]);
        // The cast of F799 keeps the target that it has chosen then.
        let mut expected = vec![(75, SLIME), (147, SLIME), (192, GOPRO)];
        expected.extend((0..9).map(|i| (265 + 72 * i, drawn)));
        expected.push((913, SLIME));
        assert_eq!(reached(&b, 0), expected, "taunt {taunt}");
    }
}

/// Without the tag the order alone decides. With it and room for all, those that have it come first,
/// and each trades its place with the next of the others, which are no longer in order.
#[test]
fn the_tag_only_changes_the_order_of_the_targets() {
    for (tags, most, expected) in [
        (["", "", ""], 1, vec![SABER]),
        (["", "", "sarkaz"], 1, vec![GOPRO]),
        // Exactly the same text.
        (["Sarkaz", "", "sarkaz_2"], 1, vec![SABER]),
        (["", "", ""], 3, vec![SABER, SLIME, GOPRO]),
        (["", "", "sarkaz"], 3, vec![GOPRO, SLIME, SABER]),
        (["sarkaz", "", "sarkaz"], 3, vec![SLIME, GOPRO, SABER]),
    ] {
        let (_root, data) = field_of(|rows, row| {
            marking(row);
            let heavier = &mut rows[1]["value"][0]["enemyData"]["attributes"];
            heavier["massLevel"]["m_value"] = json!(2);
            for (i, own) in tags.iter().enumerate() {
                tag(rows, i, json!([own]));
            }
        });
        let (_export, prefabs) = mark_by_a_shot(|selector| {
            *field(selector, "_maxNum") = json!(most);
        });
        let mut b = begin(&data, &prefabs, [(150, 2)]);
        replay::advance_to(&mut b, 192);
        let reached: Vec<_> = reached(&b, 192).iter().map(|&(_, key)| key).collect();
        assert_eq!(reached, expected, "{tags:?} {most}");
    }
}

#[test]
fn what_no_battle_executes_is_refused_by_its_field() {
    let (_root, data) = field_of(|_, _| {});
    let skill = "skchr_toddi_1 level 1 prefab skchr_toddi_1";
    for (name, value) in [("_waitForAttackEvent", 1), ("_waitForCasting", 0)] {
        let (_export, prefabs) = switch_alone(|ability| *field(ability, name) = json!(value));
        // Without the wait it asks for the usual pair.
        let field = format!("{skill} ActiveBuffAbility._waitForAttackEvent");
        refused(&data, &prefabs, &field);
    }
    let mut r = switch_record(|_| {});
    *field(
        component(&mut r, "Torappu.Battle.CastSkill"),
        "_switchToState",
    ) = json!(1);
    let (_export, prefabs) = edited(&ENEMIES, "skill", SWITCH, &r);
    refused(
        &data,
        &prefabs,
        &format!("{skill} CastSkill._switchToState"),
    );

    // One attack for both modes, on the root, which both can cast. It has one board.
    let mut unit = record("character", TODDIFONS);
    let root = unit[0][0].as_i64().unwrap();
    let trigger = field(mode0(&mut unit), "_attackTrigger").clone();
    let own = field(mode0(&mut unit), "_attack")[1].clone();
    let attack = take(&mut unit, |o| o[0] == own);
    add(&mut unit, attack, 7, root);
    let modes = unit.as_array_mut().unwrap().iter_mut();
    for mode in modes.filter(|o| o[1] == "Torappu.Battle.UnitMode") {
        *field(mode, "_attack") = json!([0, 7]);
        *field(mode, "_attackTrigger") = trigger.clone();
    }
    let root = exported(&ENEMIES, |kind, key| match (kind, key) {
        ("skill", SWITCH) => Some(switch_record(|_| {})),
        ("character", TODDIFONS) => Some(unit.clone()),
        _ => None,
    });
    let prefabs = PrefabData::open(&root.0).unwrap();
    refused(
        &data,
        &prefabs,
        "_modes[1]._attack[atk_scale] from skchr_toddi_1 level 1",
    );

    let (_export, prefabs) = switch_alone(|_| {});
    for (key, value) in [("attack@max_target", 1.), ("attack@atk_scale", -1.)] {
        let (_root, data) = field_of(|_, row| {
            let entry = json!({ "key": key, "value": value });
            row["blackboard"] = json!([entry]);
        });
        let key = key.strip_prefix("attack@").unwrap();
        let field = format!("_modes[1]._attack[{key}] from skchr_toddi_1 level 1");
        refused(&data, &prefabs, &field);
    }

    let (_root, data) = field_of(|_, row| marking(row));
    for (name, value) in [("_filterTag", json!("")), ("_secondaryFilter", json!(3))] {
        let (_export, prefabs) = mark_by_a_shot(|s| *field(s, name) = value.clone());
        refused(&data, &prefabs, &format!("RangedAttack._selector.{name}"));
    }
}

const CEMENT: &str = "char_464_cement";
const BLAST: &str = "skchr_cement_1";
const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
const TOGGLED: &str = "Torappu.Battle.Abilities.ToggleablePassiveBuffAbility";
const MELEE: &str = "Torappu.Battle.Abilities.MeleeAttack";
const TRIGGER: &str = "Torappu.Battle.SelectorTrigger";

/// The PassiveBuffAbility of her trait as the whole of it. `edit` gets it with its own buff, which
/// stops the SP, and that of the other one, which does nothing but come before it.
fn trait_record(edit: impl Fn(&mut Value)) -> Value {
    let mut r = record("character", CEMENT);
    let other = field(component(&mut r, TOGGLED), "_buffs")[0].clone();
    let stopping = component(&mut r, PASSIVE);
    let id = stopping[0].clone();
    buffs(stopping).push(other);
    edit(stopping);
    let own = component(&mut r, "Torappu.Battle.Character");
    *field(own, "_traitAbility") = json!([0, id]);
    r
}

fn buffs(ability: &mut Value) -> &mut Vec<Value> {
    field(ability, "_buffs").as_array_mut().unwrap()
}

fn trait_alone(edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    edited(&ENEMIES, "character", CEMENT, &trait_record(edit))
}

/// The row of [`BLAST`] in which each level costs 1 SP and starts with it.
fn ready(_: &mut [Value], skill: &mut Value) {
    for level in skill["levels"].as_array_mut().unwrap() {
        (level["spData"]["spCost"], level["spData"]["initSp"]) = (json!(1), json!(1));
    }
}

/// Cement in the way at F1, whose level `level` of [`BLAST`] is cast at each of `ops` until it is.
fn cement(
    (data, prefabs): (&GameData, &PrefabData),
    level: i32,
    ops: impl IntoIterator<Item = u32>,
) -> Result<BattleController, String> {
    let input = input(&[(CEMENT, 1, (1, 4), 1)]);
    let ops = ops.into_iter().map(|frame| (frame, 2));
    let run = load_with(data, prefabs, input, level, ops)?;
    Ok(replay::recorded(Arc::new(run), 0))
}

/// The frames in which the skill of the operator with this UID is paid for.
fn paid(b: &BattleController, own: u32) -> Vec<u32> {
    let paid = story(b, |e| {
        matches!(e, Event::Skill { uid, .. } if *uid == own).then_some(())
    });
    paid.into_iter().map(|(frame, ())| frame).collect()
}

/// The first level costs 9 SP, which come in 270 updates. The one buff stops them and the other lets
/// them come, by nothing but its place before it in their group.
#[test]
fn of_a_group_the_highest_priority_acts_and_of_equal_ones_the_first() {
    let (_root, data) = lane(BLAST, |_, _| {});
    // Each with its `priority`, and whether the group is that of the first.
    let (stop, none) = ("sp_recovery_stopped", "sp_recovery");
    for (rows, comes) in [
        (vec![(stop, -1, true)], false),
        (vec![(none, 1, true)], true),
        // As in the record.
        (vec![(stop, -1, true), (none, 1, true)], true),
        (vec![(none, 1, true), (stop, -1, true)], true),
        (vec![(stop, 2, true), (none, 1, true)], false),
        // -1 stands for the sum of the modifiers, of which there are none, not for less than 0.
        (vec![(none, -1, true), (stop, 0, true)], true),
        (vec![(stop, 0, true), (none, -1, true)], false),
        (vec![(stop, -1, true), (none, 1, false)], false),
    ] {
        let (_export, prefabs) = trait_alone(|own| {
            let [first, second] = &buffs(own)[..] else {
                panic!("two buffs");
            };
            let of = |key| if key == stop { first } else { second };
            let chosen: Vec<_> = rows.iter().map(|row| of(row.0).clone()).collect();
            *buffs(own) = chosen;
            for (i, &(_, priority, shares)) in rows.iter().enumerate() {
                let group = if shares { stop } else { "" };
                *nested(own, &format!("_buffs.{i}.priority")) = json!(priority);
                *nested(own, &format!("_buffs.{i}.overrideKey")) = json!(group);
            }
        });
        let mut b = cement((&data, &prefabs), 1, 30..400).unwrap();
        replay::advance_to(&mut b, 400);
        let expected = if comes { vec![271] } else { vec![] };
        assert_eq!(paid(&b, 1), expected, "{rows:?}");
    }
}

/// F100 finds 3 points and 9 updates towards the next one. 2 s are 61 updates, of which the last one
/// already recovers again.
#[test]
fn stopped_sp_go_on_from_where_they_were() {
    let (_root, data) = lane(BLAST, |_, _| {});
    // A group that is the key of no buff.
    let (_export, prefabs) = trait_alone(|own| {
        for i in 0..2 {
            *nested(own, &format!("_buffs.{i}.overrideKey")) = json!("shared");
        }
    });
    let mut b = cement((&data, &prefabs), 1, 30..400).unwrap();
    replay::advance_to(&mut b, 100);
    let stop = Buff {
        key: "stop".into(),
        lifetime: Some(Fp::from(2)),
        modifiers: vec![],
        flags: vec![Flag::SpRecoverStopped],
    };
    let own = find(&b, 1);
    for key in ["sp_recovery", "sp_recovery_stopped", "shared"] {
        let taken = Buff {
            key: key.into(),
            ..stop.clone()
        };
        assert!(b.add_buff(own, None, taken).is_err());
    }
    b.add_buff(own, None, stop).unwrap();
    replay::advance_to(&mut b, 400);
    assert_eq!(paid(&b, 1), [271 + 60]);
}

/// Null in the table is an empty board, so the buff keeps the value of the prefab.
#[test]
fn a_trait_without_data_has_an_empty_board() {
    let (_root, data) = lane(BLAST, |_, _| {});
    for (loaded, share) in [(0, 0.5), (1, 0.5)] {
        let (_export, prefabs) = trait_alone(|own| {
            // ATK by a multiplier.
            *nested(own, "_buffs.1.attributes.attributeModifiers") =
                json!([[1, 1, "3f000000", loaded, 0]]);
        });
        let mut b = cement((&data, &prefabs), 1, []).unwrap();
        replay::advance_to(&mut b, 200);
        let hit = story(&b, |event| match *event {
            Event::Damage {
                source: 1, amount, ..
            } => Some(Fp::from_raw(amount)),
            _ => None,
        });
        let atk = Fp::from(460);
        assert_eq!(hit, [(197, atk + atk * Fp::from_float(share))]);
    }
}

#[test]
fn cement_loads_with_each_level_of_one_charge() {
    let (_root, data) = lane(BLAST, |_, _| {});
    let (_export, prefabs) = trait_alone(|_| {});
    for level in 1..=6 {
        cement((&data, &prefabs), level, [300]).unwrap();
    }
    let error = cement((&data, &prefabs), 7, []).err().unwrap();
    assert!(
        error.contains("spData.maxChargeTime: require one charge"),
        "{error}"
    );
    let mut input = input(&[(CEMENT, 1, (1, 4), 1)]);
    input.squad[0].level = 50;
    Run::load(&data, ID, &prefabs, &input).unwrap();
}

fn strike(b: &BattleController, from: u32, to: u32) -> Vec<(u32, String)> {
    let own = story(b, |event| match *event {
        Event::CharState { uid: 1, from, to } => Some(format!("{from}>{to}")),
        Event::Skill { uid: 1, sp } => Some(format!("skill {}", sp / SECOND)),
        Event::CastEnd { uid: 1, reason, .. } => Some(format!("end {reason}")),
        Event::Effect { uid: 1, target } => Some(format!("hit {target}")),
        _ => None,
    });
    let own = own.into_iter().filter(|row| (from..=to).contains(&row.0));
    own.collect()
}

fn told(rows: &[(u32, &str)]) -> Vec<(u32, String)> {
    rows.iter()
        .map(|&(frame, row)| (frame, row.into()))
        .collect()
}

/// Her trigger needs a target as the operation comes, even one that she blocks already. Without any
/// she only leaves her state and what she was doing, and the operation is over.
#[test]
fn an_aimed_strike_without_a_target_costs_nothing_and_ends_the_attack() {
    let (_root, data) = lane(BLAST, ready);
    let (_export, prefabs) = trait_alone(|own| buffs(own).truncate(1));
    let mut b = cement((&data, &prefabs), 1, [100, 185, 220]).unwrap();
    replay::advance_to(&mut b, 182);
    let hidden = Buff {
        key: "hidden".into(),
        lifetime: Some(Fp::from_float(0.5)),
        modifiers: vec![],
        flags: vec![Flag::Invincible],
    };
    let slime = find(&b, 2);
    b.add_buff(slime, None, hidden).unwrap();
    replay::advance_to(&mut b, 240);
    let expected = told(&[
        (32, "7>1"),
        (100, "1>4"),
        (100, "4>1"),
        (180, "1>2"),
        // In the wind-up of the attack that began in F180.
        (185, "end 1"),
        (185, "2>4"),
        (185, "4>1"),
    ]);
    assert_eq!(strike(&b, 0, 197), expected);
    assert_eq!(paid(&b, 1), [220]);
}

/// All that stand on her tile by the time of the event, F18 after the start, with the scale of the
/// level.
#[test]
fn an_aimed_strike_reaches_every_enemy_at_its_event() {
    let (_root, data) = lane(BLAST, ready);
    let (_export, prefabs) = trait_alone(|own| buffs(own).truncate(1));
    for (level, scale) in [(1, 1.5), (6, 2.2)] {
        let mut b = cement((&data, &prefabs), level, [600]).unwrap();
        replay::advance_to(&mut b, 660);
        let rows = strike(&b, 598, 649);
        let hits = [(618, "hit 2"), (618, "hit 3"), (618, "hit 4")];
        let around = [&[(600, "end 1"), (600, "2>4"), (600, "skill 1")], &hits[..]].concat();
        let around = [&around[..], &[(648, "4>1"), (648, "end 0"), (649, "1>2")]].concat();
        assert_eq!(rows, told(&around));
        let damage = story(&b, |event| match *event {
            Event::Damage {
                source: 1, amount, ..
            } => Some(Fp::from_raw(amount)),
            _ => None,
        });
        let scaled = Fp::from(460) * Fp::from_float(scale);
        let own = damage.iter().filter(|hit| hit.0 == 618);
        assert_eq!(own.map(|hit| hit.1).collect::<Vec<_>>(), [scaled; 3]);
    }
}

/// Toddifons kills the slime in F223, and the next enemy is not there yet. Nothing but that cast can
/// have given back the SP, for they are stopped all the time.
#[test]
fn an_aimed_strike_that_loses_its_target_gives_the_sp_back() {
    let (_root, data) = lane(BLAST, |rows, skill| {
        ready(rows, skill);
        let hp = &mut rows[0]["value"][0]["enemyData"]["attributes"]["maxHp"];
        hp["m_value"] = json!(1500);
    });
    let (_export, prefabs) = trait_alone(|own| buffs(own).truncate(1));
    let input = input(&[(CEMENT, 1, (1, 4), 1), (TODDIFONS, 2, (2, 1), 1)]);
    let run = load_with(&data, &prefabs, input, 1, [(210, 2), (300, 2), (400, 2)]).unwrap();
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 500);
    let lost = [
        (210, "end 1"),
        (210, "2>4"),
        (210, "skill 1"),
        (228, "4>1"),
        (228, "end 3"),
    ];
    assert_eq!(strike(&b, 210, 228), told(&lost));
    assert_eq!(paid(&b, 1), [210, 300]);
}

#[test]
fn a_group_and_an_aimed_strike_that_no_battle_executes_are_refused_by_their_field() {
    let (_root, data) = lane(BLAST, ready);
    let refused = |prefabs: &PrefabData, path: &str| {
        let error = cement((&data, prefabs), 1, []).err().unwrap();
        assert!(error.contains(path), "{path}\n{error}");
    };
    let at = "PassiveBuffAbility._buffs[1].";
    let trait_buff = "char_464_cement.trait buff sp_recovery";
    for (name, value, path) in [
        (
            "priority",
            json!(-2),
            &*format!("{at}priority: require -1 or a nonnegative integer"),
        ),
        (
            "overrideType",
            json!(1),
            &format!("{at}overrideType: require"),
        ),
        (
            "disableOverride",
            json!(1),
            &format!("{at}disableOverride: require"),
        ),
        (
            "independentCharacterSource",
            json!(1),
            &format!("{at}independentCharacterSource: require"),
        ),
        (
            "overrideKey",
            json!("a^1"),
            &format!("{trait_buff}: require no ^"),
        ),
    ] {
        let (_export, prefabs) = trait_alone(|own| {
            *nested(own, &format!("_buffs.1.{name}")) = value.clone();
        });
        refused(&prefabs, path);
    }
    // A buff that does not name the group of another one, but has its key.
    let (_export, prefabs) = trait_alone(|own| {
        *nested(own, "_buffs.1.buffKey") = json!("sp_recovery_stopped");
        *nested(own, "_buffs.1.overrideKey") = json!("");
    });
    refused(
        &prefabs,
        "require one priority for the buffs with one key on a unit",
    );

    let own = trait_record(|_| {});
    let skill = "prefab skchr_cement_1";
    let cast = "Torappu.Battle.CastSkill";
    let blocked = "Torappu.Battle.BlockedOrAdvancedSelector";
    for (class, name, value, path) in [
        (cast, "_allowNoTarget", json!(1), "CastSkill."),
        (cast, "_recoverSpIfNoTarget", json!(0), "CastSkill."),
        (cast, "_useTriggerInManualMode", json!(0), "CastSkill."),
        (MELEE, "_allowNoTarget", json!(1), "MeleeAttack."),
        (MELEE, "_faceToTarget", json!(0), "MeleeAttack."),
        (TRIGGER, "_minTargetNum", json!(2), "CastSkill._trigger."),
        (blocked, "_postFilter", json!(1), "CastSkill._trigger."),
    ] {
        let mut r = record("skill", BLAST);
        *field(component(&mut r, class), name) = value;
        let root = exported(&ENEMIES, |kind, key| match (kind, key) {
            ("skill", BLAST) => Some(r.clone()),
            ("character", CEMENT) => Some(own.clone()),
            _ => None,
        });
        let prefabs = PrefabData::open(&root.0).unwrap();
        refused(&prefabs, &format!("{skill} {path}{name}: require"));
    }
}
