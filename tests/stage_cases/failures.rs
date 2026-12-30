//! What a load that fails reports: everything that is wrong, each thing once, in the order in which the
//! data is read, and of which kind it is.
use crate::common::{
    CHARS, ID, MISC, MODULE_LEVELS, PREFABS, Root, SABER, SCRIPTS, SLIME, STAGES, TEMPLATES,
    export, fnv1a64,
};
use crate::operators::{MATOIMARU, PLUME};
use crate::traits::{FIXTURE, with_module};
use crate::unit_modes::{edited, field, mode0, read, record, whole_export};
use arknights_sim::stage::Kind::{self, BadData, MissingPart};
use arknights_sim::stage::{GameData, Input, Operation, PrefabData, Run};
use serde_json::{Value, json};

const START: &str = "/gyuki_e_muso[heal]/eventToActions/ON_BUFF_START";
const AFTER: &str = "/gyuki_e_muso/eventToActions/ON_POST_TRY_SET_HP_ZERO";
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
        tile: arknights_sim::stage::GridPosition { row: 2, col: 6 },
        ..first
    });
    input
}

#[test]
fn a_failure_names_its_kind_its_place_and_its_user() {
    let run = crate::operators::run(&FIXTURE, &pair(), &PREFABS).unwrap();
    let mut battle = crate::common::replay::recorded(std::sync::Arc::new(run), 0);
    crate::common::replay::advance_to(&mut battle, 3);
    let buffs = crate::common::replay::buffs(&battle);
    let starts: Vec<_> = battle
        .trace()
        .unwrap()
        .iter()
        .filter_map(|row| match row.event {
            arknights_sim::trace::Event::BuffOn {
                buff: buff @ 1.., ..
            } => Some(buffs[&buff].1),
            _ => None,
        })
        .collect();
    assert_eq!(starts, ["gyuki_t_1", "gyuki_e_muso", "falco_tr_1"]);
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
            class("SetBuildableHighLightUpdaterDirty"),
            MissingPart,
            format!("{heal}.ON_BUFF_START[0].$type: no part is registered for SetBuildableHighLightUpdaterDirty"),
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
            format!("{heal}.ON_BUFF_START[0]: null action has no allowed source"),
        ),
        // The report names who will bring it.
        (
            TEMPLATES,
            "/gyuki_e_muso[heal]/eventToActions/ON_STAGE_END".into(),
            json!([]),
            MissingPart,
            format!(
                "{heal}.ON_STAGE_END: nothing brings the event ON_STAGE_END yet (cooperate mode)"
            ),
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
            json!("NOBODY"),
            BadData,
            format!("{heal}.ON_BUFF_START[0]._healTarget: require an ActionTargetType"),
        ),
        (
            TEMPLATES,
            format!("{AFTER}/1/_buff/isDamageMissable"),
            json!("yes"),
            BadData,
            format!("{muso}[1]._buff.isDamageMissable: expected boolean"),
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
            MISC,
            "/levelScenePairs".into(),
            json!({"Obt/Main/level_main_00-01":{"levelId":"../outside", "sceneId":""}}),
            BadData,
            "levelScenePairs.Obt/Main/level_main_00-01.levelId: require a relative level path beneath levels/".into(),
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
    let row = "/stages/main_00-01/stageId";
    set(&mut cut, STAGES, row, json!("other"));
    // 2E0908C now gathers this list; an unsafe script path fails before reading it.
    cut[SCRIPTS]["levelScriptDataEnemyDict"] = json!({SLIME:["../bad"]});
    set(&mut cut, TEMPLATES, &format!("{START}/0/_future"), json!(0));
    let source = "/kill_to_add_cost/eventToActions/ON_TARGET_KILLED/0/_sourceType";
    set(&mut cut, TEMPLATES, source, json!("NOBODY"));
    let first = told(&cut, &PREFABS, &pair());
    let heal = "template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions.ON_BUFF_START[0]";
    let expected = [
        "stages[main_00-01].stageId: stageId must equal the dictionary key".to_owned(),
        "../bad: require one script key".to_owned(),
        format!("{MODULE} {heal}._future: expected known field"),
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

/// An export after an update of the game has given a class one more field.
#[test]
fn a_field_of_a_component_that_nobody_reads_is_reported() {
    let load = |class: &str| {
        let root = whole_export(&[SLIME, SABER], |kind, key| {
            let hers = kind == "character" && key == MATOIMARU;
            if !(hers || kind == "enemy" || key == "tile_road") {
                return None;
            }
            let mut r = record(kind, key);
            let objects = r.as_array_mut().unwrap().iter_mut();
            for object in objects.filter(|object| object[1] == class) {
                object[2].as_array_mut().unwrap().push(json!(0));
            }
            Some(r)
        });
        let path = |name: &str| root.0.join(name).to_str().unwrap().to_owned();
        let (mut schema, mut manifest) = (read(&path("schema.json")), read(&path("manifest.json")));
        let mut types = schema.as_array_mut().unwrap().iter_mut();
        let ty = types.find(|ty| ty["type"] == class).unwrap();
        let fields = ty["tree"][3].as_array_mut().unwrap();
        fields.push(json!(["int", "_future", 0, []]));
        let schema = schema.to_string();
        std::fs::write(path("schema.json"), &schema).unwrap();
        manifest["schema"] = json!(format!("{:016x}", fnv1a64(schema.as_bytes())));
        export::save(&root, &manifest);
        told(
            &FIXTURE,
            &PrefabData::open(&root.0).unwrap(),
            &with_module(1),
        )
    };
    let place = |owner: &str, path: &str| {
        let text = format!("{owner}{path}._future: expected known field");
        (MissingPart, text)
    };
    let mode = |owner| place(owner, "._modes[0]");
    let all = [mode(MATOIMARU), mode(SLIME), mode(SABER)];
    assert_eq!(load("Torappu.Battle.UnitMode"), all);
    let all = [SLIME, SABER].map(|enemy| place(enemy, ""));
    assert_eq!(load("Torappu.Battle.Enemy"), all);
    let tile = place("mapData.tiles[].tileKey tile_road Tile", "");
    assert_eq!(load("Torappu.Battle.Tile"), [tile]);
}

#[test]
fn a_field_of_an_operator_that_nobody_reads_is_reported() {
    let own = format!("/{MATOIMARU}");
    for path in [
        "",
        "/mainPower",
        "/phases/2",
        "/phases/2/attributesKeyFrames/0",
        "/phases/2/attributesKeyFrames/0/data",
        "/talents/0",
        "/talents/0/candidates/0",
    ] {
        let mut cut = FIXTURE.clone();
        set(&mut cut, CHARS, &format!("{own}{path}/_future"), json!(0));
        let told = told(&cut, &PREFABS, &with_module(1));
        let [(MissingPart, text)] = &told[..] else {
            panic!("{path}: {told:#?}");
        };
        assert!(text.ends_with("_future: expected known field"), "{text}");
    }
}

#[test]
fn an_enemy_that_cannot_be_read_hides_nothing_but_itself() {
    let mut r = record("enemy", SLIME);
    *field(mode0(&mut r), "_combat") = json!([0, 7]);
    let (_export, prefabs) = edited(&[SLIME, SABER], "enemy", SLIME, &r);
    let mut cut = FIXTURE.clone();
    cut[SCRIPTS]["levelScriptDataEnemyDict"] = json!({SABER:["../bad"]});
    let told = told(&cut, &prefabs, &with_module(1));
    let [(BadData, slime), (BadData, saber)] = &told[..] else {
        panic!("{told:#?}");
    };
    assert!(slime.contains("_combat: reference [0,7] names no object"));
    assert_eq!(*saber, "../bad: require one script key");
}

#[test]
fn one_cause_is_reported_once_for_each_user() {
    let mut cut = FIXTURE.clone();
    let create = cut[TEMPLATES].pointer(AFTER).unwrap()[1].clone();
    let list = cut[TEMPLATES].pointer_mut(AFTER).unwrap();
    // Matoimaru gets the template from both nodes.
    list.as_array_mut().unwrap().insert(1, create);
    set(&mut cut, TEMPLATES, &format!("{START}/0/_future"), json!(0));
    let heal = "template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions.ON_BUFF_START[0]";
    let hers = format!("{MODULE} {heal}._future: expected known field");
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
    let its = format!("squad[2].{PLUME}.trait.candidates[0] {heal}._future: expected known field");
    let expected = [(MissingPart, hers), (MissingPart, its)];
    assert_eq!(told(&cut, &prefabs, &pair()), expected);
}

/// Native loads the nodes of an event whether or not anything ever brings it (2740734).
#[test]
fn an_event_that_nothing_brings_does_not_hide_its_nodes() {
    let mut cut = FIXTURE.clone();
    let node = json!([{ "$type": "Torappu.Battle.Action.Nodes+Unregistered, Assembly-CSharp" }]);
    let list = "/gyuki_e_muso[heal]/eventToActions/ON_STAGE_END";
    set(&mut cut, TEMPLATES, list, node);
    let list = format!(
        "{MODULE} template gyuki_e_muso creates gyuki_e_muso[heal].eventToActions.ON_STAGE_END"
    );
    let expected = [
        format!("{list}: nothing brings the event ON_STAGE_END yet (cooperate mode)"),
        format!("{list}[0].$type: no part is registered for Unregistered"),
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
    let row = "/stages/main_00-01/stageId";
    set(&mut cut, STAGES, row, json!("other"));
    let both = told(&cut, &PREFABS, &input);
    let both: Vec<_> = both.iter().map(|(_, text)| &**text).collect();
    assert_eq!(
        both,
        [
            "stages[main_00-01].stageId: stageId must equal the dictionary key",
            time
        ]
    );
}
