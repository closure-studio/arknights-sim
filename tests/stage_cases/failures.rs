//! What a load that fails reports: everything that is wrong, each thing once, in the order in which the
//! data is read, and of which kind it is.
use crate::common::{CHARS, DB, ID, MODULE_LEVELS, PREFABS, Root, SABER, SLIME, STAGES, TEMPLATES};
use crate::operators::PLUME;
use crate::traits::{FIXTURE, with_module};
use crate::unit_modes::{edited, field, mode0, record};
use arknights_sim::stage::Kind::{self, BadData, MissingPart, OutOfScope};
use arknights_sim::stage::{GameData, Input, Operation, PrefabData, Run};
use serde_json::{Value, json};

const START: &str = "/gyuki_e_muso[heal]/eventToActions/ON_BUFF_START";
const AFTER: &str = "/gyuki_e_muso/eventToActions/ON_POST_TRY_SET_HP_ZERO";
/// The rule for whom a node can mean.
const OTHER: &str = "require another than MODIFIER_ORIGINAL_SOURCE";
const MODULE: &str =
    "squad[1].uniequip_002_gyuki.phases[0].parts[0].overrideTraitDataBundle.candidates[0]";

/// The failures of a run with these data, without their files.
fn told(cut: &Value, prefabs: &PrefabData, input: &Input) -> Vec<(Kind, String)> {
    let root = Root::write(cut);
    let run = Run::load(&GameData::open(&root.0).unwrap(), ID, prefabs, input);
    let error = run.err().expect("accepted");
    let told = error.failures().iter().map(|failure| {
        let text = failure.to_string();
        let (_, text) = text.split_once(".json: ").unwrap();
        (failure.kind(), text.to_owned())
    });
    told.collect()
}

fn set(cut: &mut Value, file: &str, pointer: &str, value: Value) {
    let (parent, name) = pointer.rsplit_once('/').unwrap();
    let parent = cut[file].pointer_mut(parent).unwrap();
    match parent.as_array_mut() {
        Some(list) => list[name.parse::<usize>().unwrap()] = value,
        None => parent[name] = value,
    }
}

/// Matoimaru with her module and Plume.
fn pair() -> Input {
    let mut input = with_module(1);
    let mut plume = input.squad[0].clone();
    (plume.card, plume.character, plume.module) = (2, PLUME.into(), None);
    (plume.phase, plume.level) = (0, 1);
    input.squad.push(plume);
    let first = input.operations[0];
    input.operations.push(Operation {
        stamp: (2f32 / 30.).to_bits(),
        card: 2,
        ..first
    });
    input
}

#[test]
fn a_failure_names_its_kind_its_place_and_its_user() {
    let class = |name: &str| {
        json!(format!(
            "Torappu.Battle.Action.Nodes+{name}, Assembly-CSharp"
        ))
    };
    let creates = |template: &str| {
        let mut node = FIXTURE[TEMPLATES].pointer(AFTER).unwrap()[1].clone();
        node["_buff"]["templateKey"] = json!(template);
        node
    };
    let heal = format!("{MODULE} template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions");
    let muso = format!("{MODULE} template gyuki_e_muso.eventToActions.ON_POST_TRY_SET_HP_ZERO");
    for (file, pointer, value, kind, text) in [
        // In a template that only another template names.
        (
            TEMPLATES,
            format!("{START}/0/$type"),
            class("BlockDamage"),
            MissingPart,
            format!("{heal}.ON_BUFF_START[0].$type: no part is registered for BlockDamage"),
        ),
        (
            TEMPLATES,
            "/gyuki_e_muso[heal]/eventToActions/ON_NO_EVENT".into(),
            json!([]),
            BadData,
            format!("{heal}.ON_NO_EVENT: require an event of a buff"),
        ),
        // RunActions throws at it (3377290).
        (
            TEMPLATES,
            format!("{START}/0"),
            json!(null),
            BadData,
            format!("{heal}.ON_BUFF_START[0]: expected object"),
        ),
        // The report names who will bring it.
        (
            TEMPLATES,
            "/gyuki_e_muso[heal]/eventToActions/ON_BUFF_TRIGGER".into(),
            json!([]),
            MissingPart,
            format!("{heal}.ON_BUFF_TRIGGER: nothing brings the event ON_BUFF_TRIGGER yet (T4)"),
        ),
        (
            TEMPLATES,
            format!("{START}/0/_future"),
            json!(0),
            MissingPart,
            format!("{heal}.ON_BUFF_START[0]._future: expected known field"),
        ),
        (
            TEMPLATES,
            format!("{START}/0/_healTarget"),
            json!("MODIFIER_ORIGINAL_SOURCE"),
            MissingPart,
            format!("{heal}.ON_BUFF_START[0]._healTarget: {OTHER}"),
        ),
        // Each creates the other.
        (
            TEMPLATES,
            format!("{START}/0"),
            creates("gyuki_e_muso"),
            MissingPart,
            format!(
                "{heal}.ON_BUFF_START[0]._buff.templateKey: require a template that does not create itself"
            ),
        ),
        (
            TEMPLATES,
            format!("{AFTER}/1"),
            creates("nowhere"),
            BadData,
            format!("{muso}[1]._buff.templateKey nowhere: require a template of this name"),
        ),
        (
            TEMPLATES,
            format!("{AFTER}/1/_buff/buffKey"),
            json!(5),
            BadData,
            format!("{muso}[1]._buff.buffKey: expected string"),
        ),
        (
            STAGES,
            "/stages/main_00-01/stageType".into(),
            json!("CAMPAIGN"),
            OutOfScope,
            "stages[main_00-01].stageType: require MAIN, SUB or DAILY".into(),
        ),
    ] {
        let mut cut = FIXTURE.clone();
        set(&mut cut, file, &pointer, value);
        let told = told(&cut, &PREFABS, &with_module(1));
        assert_eq!(told, [(kind, text)], "{pointer}");
    }
}

#[test]
fn a_load_reports_what_is_wrong_with_the_stage_an_enemy_and_two_operators_at_once() {
    let mut cut = FIXTURE.clone();
    let row = "/stages/main_00-01/isStoryOnly";
    set(&mut cut, STAGES, row, json!(true));
    let skills = "/enemies/0/value/0/enemyData/skills";
    set(&mut cut, DB, skills, json!([]));
    set(
        &mut cut,
        TEMPLATES,
        &format!("{START}/0/_healTarget"),
        json!("MODIFIER_ORIGINAL_SOURCE"),
    );
    let source = "/kill_to_add_cost/eventToActions/ON_TARGET_KILLED/0/_sourceType";
    set(
        &mut cut,
        TEMPLATES,
        source,
        json!("MODIFIER_ORIGINAL_SOURCE"),
    );
    let first = told(&cut, &PREFABS, &pair());
    let heal = "template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions.ON_BUFF_START[0]";
    let expected = [
        "stages[main_00-01].isStoryOnly: require false".to_owned(),
        format!("{SLIME}.value[0].enemyData.skills: require null"),
        format!("{MODULE} {heal}._healTarget: {OTHER}"),
        format!(
            "squad[2].{PLUME}.trait.candidates[0] template kill_to_add_cost.eventToActions.ON_TARGET_KILLED[0]._sourceType: "
        ),
    ];
    assert_eq!(first.len(), expected.len(), "{first:#?}");
    for ((_, text), expected) in first.iter().zip(&expected) {
        assert!(text.starts_with(expected), "{expected}\n{text}");
    }
    assert_eq!(first, told(&cut, &PREFABS, &pair()));
}

#[test]
fn an_enemy_that_cannot_be_read_hides_nothing_but_itself() {
    let mut r = record("enemy", SLIME);
    *field(mode0(&mut r), "_combat") = json!([0, 7]);
    let (_export, prefabs) = edited(&[SLIME, SABER], "enemy", SLIME, &r);
    let mut cut = FIXTURE.clone();
    let skills = "/enemies/1/value/0/enemyData/skills";
    set(&mut cut, DB, skills, json!([]));
    let told = told(&cut, &prefabs, &with_module(1));
    let [(BadData, slime), (MissingPart, saber)] = &told[..] else {
        panic!("{told:#?}");
    };
    assert!(slime.contains("_combat: reference [0,7] names no object"));
    assert_eq!(
        *saber,
        format!("{SABER}.value[0].enemyData.skills: require null")
    );
}

#[test]
fn one_cause_is_reported_once_for_each_user() {
    let mut cut = FIXTURE.clone();
    let create = cut[TEMPLATES].pointer(AFTER).unwrap()[1].clone();
    let list = cut[TEMPLATES].pointer_mut(AFTER).unwrap();
    // Matoimaru gets the template from both nodes.
    list.as_array_mut().unwrap().insert(1, create);
    set(
        &mut cut,
        TEMPLATES,
        &format!("{START}/0/_healTarget"),
        json!("MODIFIER_ORIGINAL_SOURCE"),
    );
    let heal = "template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions.ON_BUFF_START[0]";
    let hers = format!("{MODULE} {heal}._healTarget: {OTHER}");
    let expected = [(MissingPart, hers.clone())];
    assert_eq!(told(&cut, &PREFABS, &with_module(1)), expected);

    // Plume gets it too, with the board that it needs.
    let r = record("character", PLUME);
    let text = r
        .to_string()
        .replace("\"kill_to_add_cost\"", "\"gyuki_e_muso\"");
    let r = serde_json::from_str(&text).unwrap();
    let (_export, prefabs) = edited(&[SLIME, SABER], "character", PLUME, &r);
    let board =
        "/uniequip_002_gyuki/phases/0/parts/0/overrideTraitDataBundle/candidates/0/blackboard";
    let board = cut[MODULE_LEVELS].pointer(board).unwrap().clone();
    let own = format!("/{PLUME}/trait/candidates/0/blackboard");
    set(&mut cut, CHARS, &own, board);
    let its = format!("squad[2].{PLUME}.trait.candidates[0] {heal}._healTarget: {OTHER}");
    let expected = [(MissingPart, hers), (MissingPart, its)];
    assert_eq!(told(&cut, &prefabs, &pair()), expected);
}

/// Native loads the nodes of an event whether or not anything ever brings it (2740734).
#[test]
fn an_event_that_nothing_brings_does_not_hide_its_nodes() {
    let mut cut = FIXTURE.clone();
    let node =
        json!([{ "$type": "Torappu.Battle.Action.Nodes+AdvancedApplyDamage, Assembly-CSharp" }]);
    let list = "/gyuki_e_muso[heal]/eventToActions/ON_BUFF_TRIGGER";
    set(&mut cut, TEMPLATES, list, node);
    let list = format!(
        "{MODULE} template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions.ON_BUFF_TRIGGER"
    );
    let expected = [
        format!("{list}: nothing brings the event ON_BUFF_TRIGGER yet (T4)"),
        format!("{list}[0].$type: no part is registered for AdvancedApplyDamage"),
    ];
    let expected = expected.map(|text| (MissingPart, text));
    assert_eq!(told(&cut, &PREFABS, &with_module(1)), expected);
}

/// A time that is no number is told with the rest, and the operations are not sorted by it.
#[test]
fn a_time_that_is_no_number_is_told_with_the_rest() {
    let mut input = pair();
    input.operations[0].stamp = 0x7fc0_0000;
    let time = "operation.stamp: require nonnegative FP-representable f32 times";
    let alone = [(BadData, time.to_owned())];
    assert_eq!(told(&FIXTURE, &PREFABS, &input), alone);
    let mut cut = FIXTURE.clone();
    let row = "/stages/main_00-01/isStoryOnly";
    set(&mut cut, STAGES, row, json!(true));
    let both = told(&cut, &PREFABS, &input);
    let both: Vec<_> = both.iter().map(|(_, text)| &**text).collect();
    assert_eq!(
        both,
        ["stages[main_00-01].isStoryOnly: require false", time]
    );
}
