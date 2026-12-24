//! The ability that is the trait of an operator, from its own prefab or from that of its module.
use crate::common::{
    CHARS, ID, LEVEL, MIRROR, MODULE_LEVELS, MODULES, PREFABS, Root, SABER, SKILLS, SLIME,
    TEMPLATES, replay,
};
use crate::operators::{self, MATOIMARU, PLUME, changes, input};
use crate::skills::{component, nested};
use crate::unit_modes::{self, edited, record};
use arknights_sim::engine::{
    Attribute, BattleController, Buff, Fp, InstanceId, Modifier, Operation,
};
use arknights_sim::stage::{GameData, GridPosition, Input, Module, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
const MODULE: &str = "uniequip_002_gyuki";
const PART: &str = "gyuki_equip_1_1_p1";
const MUSO: &str = "gyuki_e_muso";
const HORN: &str = "horn_t_1[reborn_effect]";
const AFTER: &str = "ON_POST_TRY_SET_HP_ZERO";

static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/{file}")).unwrap()).unwrap()
    };
    let mut cut = operators::FIXTURE.clone();
    let (table, skills) = (read(CHARS), read(SKILLS));
    for id in [MATOIMARU, PLUME] {
        cut[CHARS][id] = table[id].clone();
        for slot in table[id]["skills"].as_array().unwrap() {
            let skill = slot["skillId"].as_str().unwrap();
            cut[SKILLS][skill] = skills[skill].clone();
        }
    }
    cut[MODULES]["equipDict"][MODULE] = read(MODULES)["equipDict"][MODULE].clone();
    cut[MODULE_LEVELS][MODULE] = read(MODULE_LEVELS)[MODULE].clone();
    cut
});

/// `id` at (phase, level) on the tile where the enemies pass.
fn at(id: &str, (phase, level): (u32, i32), ops: &[(u32, u8, u32)]) -> Input {
    let mut input = input(&[id], ops);
    for operation in &mut input.operations {
        operation.tile = GridPosition { row: 3, col: 5 };
    }
    let member = &mut input.squad[0];
    (member.phase, member.level) = (phase as _, level as _);
    input
}

fn with_module(level: i32) -> Input {
    let mut input = at(MATOIMARU, (2, 70), &[(1, 0, 1)]);
    let id = MODULE.into();
    input.squad[0].module = Some(Module { id, level });
    input
}

fn play(cut: &Value, input: &Input, end: u32) -> BattleController {
    let run = operators::run(cut, input, &PREFABS).unwrap_or_else(|e| panic!("{e}"));
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, end);
    battle
}

/// The keys of the buffs that start, in order.
fn started(b: &BattleController) -> Vec<&str> {
    let records = b.trace().unwrap().iter();
    let keys = records.filter_map(|r| match &r.event {
        Event::BuffOn { key, .. } => Some(key.as_str()),
        _ => None,
    });
    keys.collect()
}

fn refusal(cut: &Value, input: &Input, prefabs: &PrefabData) -> String {
    let error = operators::run(cut, input, prefabs).err();
    error.expect("accepted")
}

/// Her talent comes at the first level of phase 2, the trait of the module at its 40th.
#[test]
fn every_build_of_matoimaru_and_plume_loads_with_its_buffs() {
    let root = Root::write(&FIXTURE);
    let data = GameData::open(&root.0).unwrap();
    let load = |input: &Input| Run::load(&data, ID, &PREFABS, input);
    let mut builds = 0;
    for (id, skills, tops) in [(MATOIMARU, 2, &[45, 60, 70][..]), (PLUME, 1, &[40, 55][..])] {
        for (phase, &top) in tops.iter().enumerate() {
            for level in [1, top] {
                for potential in 0..=5 {
                    let modules = if id == MATOIMARU && phase == 2 && level == top {
                        4
                    } else {
                        1
                    };
                    for module in 0..modules {
                        for skill in -1..skills.min(phase as i32 + 1) {
                            let ranks = match (skill, phase) {
                                (-1, _) => 0..=0,
                                (_, 0) => 1..=4,
                                (_, 1) => 1..=7,
                                _ => 1..=if id == MATOIMARU { 10 } else { 7 },
                            };
                            for rank in ranks {
                                let mut input = at(id, (phase as u32, level), &[(1, 0, 1)]);
                                let member = &mut input.squad[0];
                                member.potential = potential;
                                (member.skill, member.skill_level) = (skill, rank);
                                if module > 0 {
                                    let id = MODULE.into();
                                    member.module = Some(Module { id, level: module });
                                }
                                let what = &input.squad[0];
                                load(&input).unwrap_or_else(|e| panic!("{what:?}: {e}"));
                                builds += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(builds, 1026);

    for (input, expected) in [
        (at(PLUME, (0, 1), &[(1, 0, 1)]), &["falco_tr_1"][..]),
        (at(MATOIMARU, (1, 60), &[(1, 0, 1)]), &[]),
        (at(MATOIMARU, (2, 1), &[(1, 0, 1)]), &["gyuki_t_1"]),
        (with_module(1), &["gyuki_t_1", "gyuki_e_muso"]),
        (with_module(3), &["gyuki_t_1", "gyuki_e_muso"]),
    ] {
        assert_eq!(started(&play(&FIXTURE, &input, 2)), expected);
    }
}

/// Withdraw 2B60750-A8C: the price is that of the deployment, the ranks have lowered it already, and
/// no refund is above the first price (93-p56b #611760-611830).
#[test]
fn a_withdrawal_gives_back_the_share_of_the_prefab_up_to_the_first_price() {
    let mut cut = FIXTURE.clone();
    cut[LEVEL]["options"]["initialCost"] = json!(99);
    let frames = &mut cut[CHARS][PLUME]["phases"][1]["attributesKeyFrames"];
    for frame in frames.as_array_mut().unwrap() {
        // With both ranks 1 s is left.
        frame["data"]["respawnTime"] = json!(11);
    }
    let days = [
        (1, 0, 1),
        (2, 1, 1),
        (3, 0, 1),
        (34, 1, 1),
        (35, 0, 1),
        (66, 1, 1),
    ];
    let costs = |id: &str, potential, cut: &Value| {
        let mut input = at(id, (1, 55), &days);
        input.squad[0].potential = potential;
        let b = play(cut, &input, 70);
        changes(&b).into_iter().map(|c| c.1).collect::<Vec<_>>()
    };
    // Vanguards give back everything: 10, 15 and 20 as prices without a rank, 8, 12 and 16 with all.
    assert_eq!(costs(PLUME, 5, &cut), [-8, 8, -12, 8, -16, 8]);
    assert_eq!(costs(PLUME, 0, &cut), [-10, 10]);
    let frames = &mut cut[CHARS][MATOIMARU]["phases"][1]["attributesKeyFrames"];
    for frame in frames.as_array_mut().unwrap() {
        frame["data"]["respawnTime"] = json!(5);
    }
    // The first refund is nothing: it changes no cost, and so leaves no balance (26ED310-31C).
    let mut r = record("character", PLUME);
    let share = "_withdrawCostRecoverRatio";
    *nested(component(&mut r, "Torappu.Battle.Character"), share) = json!("00000000");
    let (_export, prefabs) = edited(&[SABER, SLIME], "character", PLUME, &r);
    let run = operators::run(&cut, &at(PLUME, (1, 55), &days[..2]), &prefabs).unwrap();
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 3);
    let kept: Vec<_> = changes(&b).into_iter().map(|c| c.1).collect();
    assert_eq!(kept, [-10, 0]);
    let balances = b.trace().unwrap().iter();
    let balances = balances.filter(|r| matches!(r.event, Event::Cost { .. }));
    assert_eq!(balances.map(|r| r.frame).collect::<Vec<_>>(), [1]);

    // Half: 15, 22 and 30 with both of her ranks.
    assert_eq!(costs(MATOIMARU, 5, &cut), [-15, 7, -22, 11, -30, 15]);
}

#[test]
fn a_trait_that_no_run_executes_is_refused_by_its_field() {
    // The part of the module, by its file and its key in the table.
    let path = format!("{MODULE}.phases[0].parts[0].resKey {PART} PassiveBuffAbility");
    for (name, value, refused) in [
        ("_selector", json!([0, 1]), "_selector"),
        (
            "_metadata.blackboardPrefix",
            json!("x"),
            "_metadata.blackboardPrefix",
        ),
        ("_ignoreIfOwnerDead", json!(1), "_ignoreIfOwnerDead"),
        ("_buffs", json!(0), "_buffs"),
        ("_buffs.0.durationKey", json!("x"), "_buffs[0].durationKey"),
    ] {
        let mut r = record("module", PART);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let ability = objects.find(|o| o[1] == PASSIVE).unwrap();
        *nested(ability, name) = value;
        let (_export, prefabs) = edited(&[SABER, SLIME], "module", PART, &r);
        let error = refusal(&FIXTURE, &with_module(1), &prefabs);
        let expected = format!("{path}.{refused}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }

    // With a key the candidate is a talent, and with a range the ability needs one.
    let candidate = "/uniequip_002_gyuki/phases/0/parts/0/overrideTraitDataBundle/candidates/0";
    for (name, refused) in [("prefabKey", "prefabKey 2"), ("rangeId", "rangeId")] {
        let mut cut = FIXTURE.clone();
        *cut[MODULE_LEVELS]
            .pointer_mut(&format!("{candidate}/{name}"))
            .unwrap() = json!("2");
        let error = refusal(&cut, &with_module(1), &PREFABS);
        let expected = format!("overrideTraitDataBundle.candidates[0] {refused}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

/// Its buff starts all the same (2B6D664-A4).
#[test]
fn a_trait_without_data_loads_with_its_buff() {
    let mut cut = FIXTURE.clone();
    cut[CHARS][PLUME]["trait"] = Value::Null;
    let b = play(&cut, &at(PLUME, (0, 1), &[(1, 0, 1)]), 2);
    assert_eq!(started(&b), ["falco_tr_1"]);
}

#[test]
fn a_template_of_a_trait_that_no_run_executes_is_refused_by_its_field() {
    const HEAL: &str = "gyuki_e_muso[heal]";
    const KILL: &str = "kill_to_add_cost";
    const BEFORE: &str = "ON_BEFORE_TRY_SET_HP_ZERO";
    let (matoimaru, plume) = (with_module(1), at(PLUME, (0, 1), &[(1, 0, 1)]));
    let creates = |template: &str| {
        let mut node = FIXTURE[TEMPLATES][MUSO]["eventToActions"][AFTER][1].clone();
        node["_buff"]["templateKey"] = json!(template);
        node
    };
    for (input, template, path, value, refused) in [
        (
            &matoimaru,
            MUSO,
            format!("{BEFORE}/0/_blockThisHpSet"),
            json!(true),
            format!("{BEFORE}[0]._blockThisHpSet"),
        ),
        (
            &matoimaru,
            MUSO,
            format!("{BEFORE}/0/_dontConsumeWhenUndeadable"),
            json!(false),
            format!("{BEFORE}[0]._dontConsumeWhenUndeadable"),
        ),
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/0/$type"),
            json!("Other"),
            format!("{AFTER}[0].$type"),
        ),
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/1/_buffOwner"),
            json!("BUFF_SOURCE"),
            format!("{AFTER}[1]._buffOwner"),
        ),
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/1/_buff/lifeTimeType"),
            json!("LIMITED"),
            format!("{AFTER}[1]._buff.lifeTimeType"),
        ),
        // Native reads through it, unlike each of its lists (274DCD8-DC).
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/1/_buff/attributes"),
            json!(null),
            format!("{AFTER}[1]._buff.attributes"),
        ),
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/1/_buff/templateKey"),
            json!("bad"),
            format!("{AFTER}[1]._buff.templateKey bad"),
        ),
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/2/_decCntIfStack"),
            json!(true),
            format!("{AFTER}[2]._decCntIfStack"),
        ),
        (
            &matoimaru,
            HEAL,
            "ON_BUFF_START/0/_ignoreHealFree".into(),
            json!(true),
            "ON_BUFF_START[0]._ignoreHealFree".into(),
        ),
        (
            &matoimaru,
            HEAL,
            "ON_BUFF_START/0/_skipModifierEvent".into(),
            json!(false),
            "ON_BUFF_START[0]._skipModifierEvent".into(),
        ),
        (
            &matoimaru,
            HEAL,
            "ON_BUFF_START/0/_getMaxHpFromTarget".into(),
            json!(true),
            "ON_BUFF_START[0]._getMaxHpFromTarget".into(),
        ),
        // It creates itself.
        (
            &matoimaru,
            HEAL,
            "ON_BUFF_START/0".into(),
            creates(HEAL),
            "ON_BUFF_START[0]._buff.templateKey".into(),
        ),
        // It creates the one that creates it.
        (
            &matoimaru,
            HEAL,
            "ON_BUFF_START/0".into(),
            creates(MUSO),
            "ON_BUFF_START[0]._buff.templateKey".into(),
        ),
        // Its start could bring others into the group before it.
        (
            &matoimaru,
            MUSO,
            format!("{AFTER}/1/_buff"),
            {
                let mut buff =
                    FIXTURE[TEMPLATES][HORN]["eventToActions"]["ON_BUFF_START"][3]["_buff"].clone();
                buff["templateKey"] = json!(HEAL);
                buff
            },
            format!("{AFTER}[1]._buff.disableOverride"),
        ),
        (
            &plume,
            KILL,
            "ON_TARGET_KILLED/0/_sourceType".into(),
            json!("BUFF_SOURCE"),
            "ON_TARGET_KILLED[0]._sourceType".into(),
        ),
        (
            &plume,
            KILL,
            "ON_TARGET_KILLED/0/$type".into(),
            json!("Other"),
            "ON_TARGET_KILLED[0].$type".into(),
        ),
    ] {
        let mut cut = FIXTURE.clone();
        let list = &mut cut[TEMPLATES][template]["eventToActions"];
        *list.pointer_mut(&format!("/{path}")).unwrap() = value;
        let error = refusal(&cut, input, &PREFABS);
        let expected = format!("template {template}.eventToActions.{refused}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
    for (input, table, pointer, refused) in [
        (
            &matoimaru,
            MODULE_LEVELS,
            "/uniequip_002_gyuki/phases/0/parts/0/overrideTraitDataBundle/candidates/0/blackboard/2/value",
            "gyuki_e_muso[heal].eventToActions.ON_BUFF_START[0].blackboard[hp_ratio]",
        ),
        (
            &plume,
            CHARS,
            "/char_192_falco/trait/candidates/0/blackboard/0/value",
            "kill_to_add_cost.eventToActions.ON_TARGET_KILLED[0].blackboard[cost]",
        ),
    ] {
        let mut cut = FIXTURE.clone();
        *cut[table].pointer_mut(pointer).unwrap() = json!(-0.5);
        let error = refusal(&cut, input, &PREFABS);
        assert!(
            error.contains(&format!("template {refused}: require")),
            "{error}"
        );
    }
}

/// Leaves the only operator so few HP that the first slime, at F325, takes them all.
fn weaken(b: &mut BattleController) -> InstanceId {
    let (id, _) = b.operators().next().unwrap();
    let lower = Modifier {
        attribute: Attribute::MaxHp,
        operation: Operation::FinalScaler,
        value: Fp::from_float(0.001),
    };
    let lower = Buff {
        key: "lower".into(),
        lifetime: None,
        modifiers: vec![lower],
        flags: vec![],
    };
    b.add_buff(id, None, lower).unwrap();
    id
}

/// The template of a talent of Horn that no reader knows as a whole: a heal and three buffs. It starts
/// here with the buff that averts the end of Matoimaru.
#[test]
fn a_start_with_four_nodes_runs_without_a_recipe() {
    let mut cut = FIXTURE.clone();
    let node = &mut cut[TEMPLATES][MUSO]["eventToActions"][AFTER][1];
    node["_buff"]["templateKey"] = json!(HORN);
    let mut b = play(&cut, &with_module(1), 300);
    let id = weaken(&mut b);
    let (from, uid) = (b.trace().unwrap().len(), b.instance_uid(id));
    replay::advance_to(&mut b, 500);
    let rows = b.trace().unwrap()[from..].iter();
    // The 4 s are 64 raw more than 120 steps.
    let rows = rows.filter_map(|r| {
        let what = match &r.event {
            Event::BuffOn { buff, key, .. } => format!("{buff} {key}"),
            Event::BuffOff { buff, .. } => format!("off {buff}"),
            Event::Damage {
                uid: hit, source, ..
            } if *hit == uid && *source == uid => "heal".into(),
            Event::HpZero { uid: gone } if *gone == uid => "zero".into(),
            _ => return None,
        };
        Some(format!("{} {what}", r.frame))
    });
    let expected = [
        "325 heal",
        "325 5 horn_t_1[effect_01]",
        "325 6 horn_t_1[effect_02]",
        "325 7 horn_t_1[effect_03]",
        "325 4 gyuki_e_muso[reborn_effect]",
        "325 off 2",
        "446 off 5",
        "446 off 6",
    ];
    assert_eq!(rows.collect::<Vec<_>>(), expected);
}

/// The UNDEADABLE buff of the trait of Kazemaru without its flag, twice in the start of another one.
#[test]
fn of_two_unique_buffs_with_one_key_only_the_first_comes() {
    let templates = unit_modes::read(&format!("data/{TEMPLATES}"));
    let trait_nodes = "/kazema_tr/eventToActions/ON_BEFORE_TRY_SET_HP_ZERO/0/_failNodes/1/_buff";
    let mut buff = templates.pointer(trait_nodes).unwrap().clone();
    buff["attributes"]["abnormalFlags"] = json!([]);
    let run = |second: &dyn Fn(&mut Value)| {
        let mut cut = FIXTURE.clone();
        for name in ["empty", "evade_physical"] {
            cut[TEMPLATES][name] = templates[name].clone();
        }
        let nodes = &mut cut[TEMPLATES][MUSO]["eventToActions"][AFTER];
        nodes[1]["_buff"]["templateKey"] = json!(HORN);
        let start = &mut cut[TEMPLATES][HORN]["eventToActions"]["ON_BUFF_START"];
        let [mut first, last] = [1, 3].map(|i| start[i].clone());
        first["_buff"] = buff.clone();
        let mut next = first.clone();
        second(&mut next["_buff"]);
        *start = json!([first, next, last]);
        cut
    };
    let mut b = play(&run(&|_| {}), &with_module(1), 300);
    weaken(&mut b);
    replay::advance_to(&mut b, 330);
    let rows = b.trace().unwrap().iter();
    let rows = rows.filter_map(|r| match &r.event {
        Event::BuffOn { buff, key, .. } if r.frame > 300 => Some((*buff, key.as_str())),
        _ => None,
    });
    let expected = [
        (5, "kazema_tr_undead"),
        (7, "horn_t_1[effect_03]"),
        (4, "gyuki_e_muso[reborn_effect]"),
    ];
    assert_eq!(rows.collect::<Vec<_>>(), expected);

    let refused = |second: &dyn Fn(&mut Value), rule: &str| {
        let error = refusal(&run(second), &with_module(1), &PREFABS);
        assert!(error.contains(rule), "{rule}\n{error}");
    };
    let default = |buff: &mut Value| buff["overrideType"] = json!("DEFAULT");
    refused(&default, "require one overrideType for the buffs with one");
    let modifier = json!([{
        "attributeType": "ATK", "formulaItem": "ADDITION", "value": 1.0,
        "loadFromBlackboard": false, "fetchBaseValueFromSourceEntity": false
    }]);
    let modifies = |buff: &mut Value| buff["attributes"]["attributeModifiers"] = modifier.clone();
    let rule = "_buff.overrideType: require DEFAULT for a buff with modifiers";
    refused(&modifies, rule);
    let nodes = |buff: &mut Value| buff["templateKey"] = json!("evade_physical");
    play(&run(&nodes), &with_module(1), 300);
}

/// The first thing in each of the 15 that no run executes yet, of the 26 exported parts. All are read
/// on the module of Matoimaru, as something else of their own operator may be refused before them.
#[test]
fn the_other_exported_module_parts_are_refused_by_their_first_field() {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/{file}")).unwrap()).unwrap()
    };
    let (table, templates) = (read(MODULE_LEVELS), read(TEMPLATES));
    for (name, field) in [
        (
            "bubble",
            "resKey bubble_equip_1_{}_p1 Torappu.Battle.Abilities.ToggleablePassiveBuffAbility",
        ),
        (
            "hmau",
            "overrideTraitDataBundle.candidates[0] template damage_resistance[IncludePure].eventToActions.ON_TAKE_DAMAGE[0].$type",
        ),
        (
            "cement",
            "resKey cement_equip_1_{}_p1 PassiveBuffAbility._buffs[0].attributeType",
        ),
        (
            "toddi",
            "addOrOverrideTalentDataBundle.candidates[0] template toddi_e_002[atk].eventToActions.ON_CALCULATE_DAMAGE[0].$type",
        ),
        (
            "tuye",
            "overrideTraitDataBundle.candidates[0] template heal_scale_up[hpratio][LE].eventToActions.ON_OUTPUT_MODIFIER",
        ),
    ] {
        for level in 1..=3 {
            let mut cut = FIXTURE.clone();
            cut[TEMPLATES] = templates.clone();
            let parts = &table[format!("uniequip_002_{name}")]["phases"][level - 1]["parts"];
            let mut parts = parts.as_array().unwrap().iter();
            let part = parts.find(|part| part["resKey"].is_string()).unwrap();
            cut[MODULE_LEVELS][MODULE]["phases"][0]["parts"][0] = part.clone();
            let error = refusal(&cut, &with_module(1), &PREFABS);
            let field = field.replace("{}", &level.to_string());
            let path = format!("{MODULE}.phases[0].parts[0].{field}: require");
            assert!(error.contains(&path), "{path}\n{error}");
        }
    }
}

/// AttachEquipIfNot 29FDDA0 takes the ability of the root, wherever the record has it.
#[test]
fn the_trait_of_a_module_is_the_ability_of_its_root_in_any_order() {
    let part = "cement_equip_1_1_p1";
    let mut r = record("module", part);
    let group = component(&mut r, "Torappu.Battle.Abilities.AbilityParallelGroup");
    *nested(group, "_alsoCheckChildrenAffecting") = json!(1);
    r.as_array_mut().unwrap().reverse();
    let (_export, prefabs) = edited(&[SLIME, SABER], "module", part, &r);
    let mut cut = FIXTURE.clone();
    cut[MODULE_LEVELS][MODULE]["phases"][0]["parts"][0]["resKey"] = json!(part);
    let error = refusal(&cut, &with_module(1), &prefabs);
    let field = format!("resKey {part} AbilityParallelGroup._alsoCheckChildrenAffecting: require");
    assert!(error.contains(&field), "{error}");
}

/// The module of each exported operator that has one, at each level, on a member of phase 2.
#[test]
fn every_module_loads_or_is_refused_by_its_first_field() {
    const TALENT: &str = "template hmau_t_1.eventToActions.ON_OUTPUT_MODIFIER: require";
    const TOGGLE: &str = "Torappu.Battle.Abilities.ToggleablePassiveBuffAbility: require";
    for (operator, top, refusal) in [
        ("126_shotst", 70, ""),
        ("143_ghost", 80, ""),
        ("201_moeshd", 80, ""),
        ("289_gyuki", 70, ""),
        ("381_bubble", 70, TOGGLE),
        ("226_hmau", 80, TALENT),
    ] {
        for level in 1..=3 {
            let mut input = at(&format!("char_{operator}"), (2, top), &[(1, 0, 1)]);
            if operator == "126_shotst" {
                input.operations[0].tile = GridPosition { row: 4, col: 3 };
            }
            let id = format!("uniequip_002_{}", &operator[4..]);
            input.squad[0].module = Some(Module { id, level });
            let error = Run::load(&MIRROR, "main_00-01", &PREFABS, &input).err();
            let error = error.map(|e| e.to_string()).unwrap_or_default();
            let what = format!("{operator} {level}: {error}");
            assert_eq!(error.is_empty(), refusal.is_empty(), "{what}");
            assert!(error.contains(refusal), "{what}");
        }
    }
}
