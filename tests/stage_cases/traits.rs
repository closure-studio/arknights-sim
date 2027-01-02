//! The ability that is the trait of an operator, from its own prefab or from that of its module.
use crate::common::{
    CHARS, ID, LEVEL, MIRROR, MODULE_LEVELS, MODULES, PREFABS, Root, SABER, SKILLS, SLIME,
    TEMPLATES, replay,
};
use crate::operators::{self, MATOIMARU, PLUME, changes, input};
use crate::skills::{component, nested};
use crate::unit_modes::{self, edited, record};
use arknights_sim::engine::{
    Attribute, AttributeModifier, BattleController, Buff, Fp, InstanceId, Operation,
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

pub(super) static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/gamedata/{file}")).unwrap()).unwrap()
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

pub(super) fn with_module(level: i32) -> Input {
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
    let buffs = replay::buffs(b);
    let records = b.trace().unwrap().iter();
    let keys = records.filter_map(|r| match r.event {
        Event::BuffOn {
            buff: buff @ 1.., ..
        } => Some(buffs[&buff].1),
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
    // The first refund is nothing: it changes no cost (26ED310-31C).
    let mut r = record("character", PLUME);
    let share = "_withdrawCostRecoverRatio";
    *nested(component(&mut r, "Torappu.Battle.Character"), share) = json!("00000000");
    let (_export, prefabs) = edited(&[SABER, SLIME], "character", PLUME, &r);
    let run = operators::run(&cut, &at(PLUME, (1, 55), &days[..2]), &prefabs).unwrap();
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 3);
    let kept: Vec<_> = changes(&b).into_iter().map(|c| c.1).collect();
    assert_eq!(kept, [-10, 0]);
    assert_eq!(operators::costs(&b, 1), [(1, 89)]);

    // Half: 15, 22 and 30 with both of her ranks.
    assert_eq!(costs(MATOIMARU, 5, &cut), [-15, 7, -22, 11, -30, 15]);
}

#[test]
fn a_trait_that_no_run_executes_is_refused_by_its_field() {
    // The part of the module, by its file and its key in the table.
    let path = "PassiveBuffAbility";
    for (name, value, refused) in [
        ("_selector", json!([0, 1]), "_selector"),
        (
            "_metadata.blackboardPrefix",
            json!("x"),
            "_metadata.blackboardPrefix",
        ),
        ("_ignoreIfOwnerDead", json!(1), "_ignoreIfOwnerDead"),
        ("_buffs", json!(0), "_buffs"),
    ] {
        let mut r = record("module", PART);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let ability = objects.find(|o| o[1] == PASSIVE).unwrap();
        *nested(ability, name) = value;
        let (_export, prefabs) = edited(&[SABER, SLIME], "module", PART, &r);
        if matches!(name, "_ignoreIfOwnerDead" | "_metadata.blackboardPrefix") {
            operators::run(&FIXTURE, &with_module(1), &prefabs).unwrap();
            continue;
        }
        let error = refusal(&FIXTURE, &with_module(1), &prefabs);
        let expected = format!("{path}.{refused}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }

    // 2B5BD50 and 2B6C5B0 route a keyed trait through talent lookup, not the trait ability.
    let candidate = "/uniequip_002_gyuki/phases/0/parts/0/overrideTraitDataBundle/candidates/0";
    for (name, expected) in [
        ("prefabKey", &["gyuki_t_1"][..]),
        ("rangeId", &["gyuki_t_1", MUSO][..]),
    ] {
        let mut cut = FIXTURE.clone();
        *cut[MODULE_LEVELS]
            .pointer_mut(&format!("{candidate}/{name}"))
            .unwrap() = json!("2");
        let b = play(&cut, &with_module(1), 2);
        assert_eq!(started(&b), expected, "{name}");
    }
}

#[test]
fn a_heal_requires_representable_scales_on_the_trait_board() {
    let id = "char_4019_ncdeer";
    let mut cut = FIXTURE.clone();
    cut[CHARS][id] = crate::common::shipped(CHARS, id);
    let mut squad = input(&[id], &[]);
    squad.squad[0] = crate::skills::member(id, 0, 0, 1);
    let run = |cut: &Value| {
        let root = Root::write(cut);
        Run::load(&root.data(), ID, &PREFABS, &squad)
    };
    run(&cut).unwrap();
    for key in ["heal_scale", "ep_heal_ratio"] {
        cut[CHARS][id]["trait"]["candidates"][0]["blackboard"] = json!([{"key":key,"value":3e9}]);
        let error = run(&cut).err().unwrap().to_string();
        assert!(error.contains(key), "{error}");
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

/// As `mudrok_t_1[recharge]` and `mudrok_t_1[shield_a]` do. The loader once refused it, also for one that
/// creates itself.
#[test]
fn templates_that_create_each_other_load() {
    const HEAL: &str = "gyuki_e_muso[heal]";
    for creates in [HEAL, MUSO] {
        let mut cut = FIXTURE.clone();
        let mut node = cut[TEMPLATES][MUSO]["eventToActions"][AFTER][1].clone();
        node["_buff"]["templateKey"] = json!(creates);
        cut[TEMPLATES][HEAL]["eventToActions"]["ON_BUFF_START"][0] = node;
        let root = Root::write(&cut);
        let data = GameData::open(&root.0).unwrap();
        let run = Run::load(&data, ID, &PREFABS, &with_module(1));
        assert!(run.is_ok(), "{creates}: {}", run.err().unwrap());
    }
}

#[test]
fn a_template_of_a_trait_that_no_run_executes_is_refused_by_its_field() {
    const HEAL: &str = "gyuki_e_muso[heal]";
    const KILL: &str = "kill_to_add_cost";
    let (matoimaru, plume) = (with_module(1), at(PLUME, (0, 1), &[(1, 0, 1)]));
    for (input, template, path, value, refused) in [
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
            json!("NOBODY"),
            format!("{AFTER}[1]._buffOwner"),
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
            HEAL,
            "ON_BUFF_START/0/_healTarget".into(),
            json!("NOBODY"),
            "ON_BUFF_START[0]._healTarget".into(),
        ),
        (
            &plume,
            KILL,
            "ON_TARGET_KILLED/0/_sourceType".into(),
            json!("NOBODY"),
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
        let expected = format!(" {template}.eventToActions.{refused}: ");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

/// Leaves the only operator so few HP that the first slime, at F325, takes them all.
fn weaken(b: &mut BattleController) -> InstanceId {
    let (id, _) = b.operators().next().unwrap();
    let lower = AttributeModifier {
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

/// How many buffs the load has made: those of the battle are numbered after them.
fn loaded(b: &BattleController) -> u32 {
    let mut rows = b.trace().unwrap().iter();
    let first = rows.find_map(|r| match r.event {
        Event::State { from: 0, buffs, .. } => Some(buffs),
        _ => None,
    });
    first.unwrap()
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
    let base = loaded(&b);
    let rows = b.trace().unwrap()[from..].iter();
    // The 4 s are 64 raw more than 120 steps.
    let rows = rows.filter_map(|r| {
        let what = match &r.event {
            Event::BuffNew { buff, key, .. } => format!("{} {key}", buff - base),
            Event::BuffOn {
                buff: buff @ 1.., ..
            } => (buff - base).to_string(),
            Event::BuffOff { buff, .. } => format!("off {}", buff - base),
            Event::Modify {
                uid: hit, source, ..
            } if *hit == uid && *source == uid => "heal".into(),
            Event::HpZero { uid: gone, .. } if *gone == uid => "zero".into(),
            _ => return None,
        };
        Some(format!("{} {what}", r.frame))
    });
    let expected = [
        "325 4 gyuki_e_muso[reborn_effect]",
        "325 heal",
        "325 5 horn_t_1[effect_01]",
        "325 5",
        "325 6 horn_t_1[effect_02]",
        "325 6",
        "325 7 horn_t_1[effect_03]",
        "325 7",
        "325 4",
        "325 off 2",
        "446 off 5",
        "446 off 6",
    ];
    assert_eq!(rows.collect::<Vec<_>>(), expected);
}

/// The UNDEADABLE buff of the trait of Kazemaru without its flag, twice in the start of another one.
#[test]
fn of_two_unique_buffs_with_one_key_only_the_first_comes() {
    let templates = unit_modes::read(&format!("data/gamedata/{TEMPLATES}"));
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
    // The first one decides, whatever the second one is (274C574), and its modifiers do not come.
    let default = |buff: &mut Value| buff["overrideType"] = json!("DEFAULT");
    let modifier = json!([{
        "attributeType": "ATK", "formulaItem": "ADDITION", "value": 1.0,
        "loadFromBlackboard": false, "fetchBaseValueFromSourceEntity": false
    }]);
    let modifies = |buff: &mut Value| buff["attributes"]["attributeModifiers"] = modifier.clone();
    for second in [&|_: &mut Value| {} as _, &default, &modifies] as [&dyn Fn(&mut Value); 3] {
        let mut b = play(&run(second), &with_module(1), 300);
        weaken(&mut b);
        replay::advance_to(&mut b, 330);
        let base = loaded(&b);
        let rows = b.trace().unwrap().iter().filter(|r| r.frame > 300);
        // Each buff, and then what its NewBuff returns.
        let rows = rows.filter_map(|r| match &r.event {
            Event::BuffNew { buff, key, .. } => Some(format!("{} {key}", buff - base)),
            Event::BuffOn { buff: 0, .. } => Some("none".into()),
            Event::BuffOn { buff, .. } => Some((buff - base).to_string()),
            _ => None,
        });
        let expected = [
            "4 gyuki_e_muso[reborn_effect]",
            "5 kazema_tr_undead",
            "5",
            "6 kazema_tr_undead",
            "none",
            "7 horn_t_1[effect_03]",
            "7",
            "4",
        ];
        assert_eq!(rows.collect::<Vec<_>>(), expected);
    }
    let nodes = |buff: &mut Value| buff["templateKey"] = json!("evade_physical");
    play(&run(&nodes), &with_module(1), 300);
}

/// Borrow the parts on Matoimaru to isolate their own dependencies.
#[test]
fn module_parts_use_the_ability_registry_then_check_their_templates() {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/gamedata/{file}")).unwrap()).unwrap()
    };
    let (table, templates) = (read(MODULE_LEVELS), read(TEMPLATES));
    for name in ["bubble", "toddi", "nightm", "tuye"] {
        for level in 1..=3 {
            let mut cut = FIXTURE.clone();
            cut[TEMPLATES] = templates.clone();
            let parts = &table[format!("uniequip_002_{name}")]["phases"][level - 1]["parts"];
            let mut parts = parts.as_array().unwrap().iter();
            let part = parts.find(|part| part["resKey"].is_string()).unwrap();
            cut[MODULE_LEVELS][MODULE]["phases"][0]["parts"][0] = part.clone();
            operators::run(&cut, &with_module(1), &PREFABS).unwrap();
            if name == "nightm" {
                let events = &mut cut[TEMPLATES]["v035_common_addsp"]["eventToActions"];
                events["ON_CALCULATE_DAMAGE"][0]["_conditionNode"]["$type"] = json!("Nobody");
                let error = refusal(&cut, &with_module(1), &PREFABS);
                let field = "addOrOverrideTalentDataBundle.candidates[0] template v035_common_addsp.eventToActions.ON_CALCULATE_DAMAGE[0]._conditionNode.$type";
                let path = format!("{MODULE}.phases[0].parts[0].{field}: ");
                assert!(error.contains(&path), "{path}\n{error}");
            }
        }
    }
}

/// 27C3ADC-B10: `sp_e_recovery_stopped` of Cement lowers the ratio at which SP come, which no buff could
/// change.
#[test]
fn a_module_can_lower_the_ratio_at_which_sp_come() {
    let table: Value =
        serde_json::from_slice(&std::fs::read(format!("data/gamedata/{MODULE_LEVELS}")).unwrap()).unwrap();
    let after = |level: usize| {
        let mut cut = FIXTURE.clone();
        let parts = &table["uniequip_002_cement"]["phases"][level]["parts"];
        let mut parts = parts.as_array().unwrap().iter();
        let part = parts.find(|part| part["resKey"].is_string()).unwrap();
        cut[MODULE_LEVELS][MODULE]["phases"][0]["parts"][0] = part.clone();
        play(&cut, &with_module(1), 2)
    };
    for level in 0..3 {
        assert!(started(&after(level)).contains(&"sp_e_recovery_stopped"));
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
    operators::run(&cut, &with_module(1), &prefabs).unwrap();
}

#[test]
fn a_module_with_a_talent_still_needs_its_root_ability_as_a_trait() {
    let part = "varkis_equip_1_3_p1";
    let mut input = at("char_4166_varkis", (2, 50), &[(1, 0, 1)]);
    input.squad[0].module = Some(Module {
        id: "uniequip_002_varkis".into(),
        level: 3,
    });
    Run::load(&MIRROR, ID, &PREFABS, &input).unwrap();
    let mut r = record("module", part);
    let rows = r.as_array_mut().unwrap();
    let index = rows.iter().position(|row| row[1] == PASSIVE).unwrap();
    let id = rows.remove(index)[0].clone();
    rows[0][2][0]
        .as_array_mut()
        .unwrap()
        .retain(|pair| pair[0][1] != id);
    let (_export, prefabs) = edited(&[SLIME, SABER], "module", part, &r);
    let error = Run::load(&MIRROR, ID, &prefabs, &input)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("resKey: require a trait"), "{error}");
}

/// The module of each exported operator that has one, at each level, on a member of phase 2.
#[test]
fn every_module_loads() {
    for (operator, top) in [
        ("126_shotst", 70),
        ("143_ghost", 80),
        ("201_moeshd", 80),
        ("289_gyuki", 70),
        ("381_bubble", 70),
        ("226_hmau", 80),
    ] {
        for level in 1..=3 {
            let mut input = at(&format!("char_{operator}"), (2, top), &[(1, 0, 1)]);
            if operator == "126_shotst" {
                input.operations[0].tile = GridPosition { row: 4, col: 3 };
            }
            let id = format!("uniequip_002_{}", &operator[4..]);
            input.squad[0].module = Some(Module { id, level });
            let run = Run::load(&MIRROR, "main_00-01", &PREFABS, &input);
            run.unwrap_or_else(|e| panic!("{operator} {level}: {e}"));
        }
    }
}
