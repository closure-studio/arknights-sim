//! The skill of a member: what its table row and its prefab configure, what is refused by name, and
//! when an operation casts it.
use crate::common::{
    ID, MIRROR, PREFAB_DIR, PREFABS, Root, SABER, SKILLS, SLIME, TEMPLATES, export, fnv1a64, replay,
};
use crate::slots::{MELEE, RANG, SPOT, input, no_pre};
use crate::unit_modes::{edited, exported, field, mode0, read, record, squad_cut};
use arknights_sim::engine::{
    Attribute, BattleController, Buff, Fp, Modifier, Operation as Op, Phase,
};
use arknights_sim::stage::{
    Assembly, BuffCast, GameData, Input, Member, Operation, PrefabData, Run, SkillCast,
    SkillConfig, SpConfig, SpSource, UnitRef,
};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};
use std::sync::Arc;

const BUBBLE: &str = "char_381_bubble";
const STEWARD: &str = "char_210_stward";
const CROISSANT: &str = "char_201_moeshd";
const HUNG: &str = "char_226_hmau";
const HEAL: &str = "skchr_spot_1";
const CAST: &str = "Torappu.Battle.CastSkill";
const ACTIVE: &str = "Torappu.Battle.Abilities.ActiveBuffAbility";
const REPLACE: &str = "Torappu.Battle.ReplacementSkill";
const SHOT: &str = "skchr_stward_1";
const MEND: &str = "skchr_hmau_1";

pub(super) fn member(character: &str, phase: usize, skill: i32, skill_level: i32) -> Member {
    let mut m = input(&[(character, 160, (2, 2), 1)]).squad.remove(0);
    (m.phase, m.skill, m.skill_level) = (phase, skill, skill_level);
    m
}

/// The member on the ground of main_00-01, or on a highland if it shoots.
fn squad(m: &Member) -> Input {
    let shoots = [RANG, "char_210_stward"].contains(&&*m.character);
    let tile = if shoots { (4, 3) } else { (2, 2) };
    let mut input = input(&[(&m.character, 160, tile, 1)]);
    input.squad = vec![m.clone()];
    input
}

fn load(data: &GameData, prefabs: &PrefabData, m: &Member) -> Result<Run, String> {
    Run::load(data, ID, prefabs, &squad(m)).map_err(|e| e.to_string())
}

fn assemble<'a>(data: &GameData, prefabs: &'a PrefabData, m: &Member) -> Assembly<'a> {
    data.assemble(prefabs, UnitRef::Member(m)).unwrap()
}

/// The mirror with an edited first level of Spot's skill.
fn row(edit: impl Fn(&mut Value)) -> (Root, GameData) {
    row_of(HEAL, edit)
}

pub(super) fn row_of(skill: &str, edit: impl Fn(&mut Value)) -> (Root, GameData) {
    let mut cut = squad_cut();
    let skills = read(&format!("data/{SKILLS}"));
    for id in [HEAL, "skcom_def_up[2]", skill] {
        cut[SKILLS][id] = skills[id].clone();
    }
    edit(&mut cut[SKILLS][skill]["levels"][0]);
    let root = Root::write(&cut);
    let data = GameData::open(&root.0).unwrap();
    (root, data)
}

pub(super) fn component<'a>(record: &'a mut Value, class: &str) -> &'a mut Value {
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    objects.find(|o| o[1] == class).unwrap()
}

/// The value below a component that field names and list positions lead to, by the schema.
pub(super) fn nested<'a>(component: &'a mut Value, path: &str) -> &'a mut Value {
    let schema = read(&format!("{PREFAB_DIR}/schema.json"));
    let mut types = schema.as_array().unwrap().iter();
    let mut node = &types.find(|t| t["type"] == component[1]).unwrap()["tree"];
    let mut value = &mut component[2];
    for step in path.split('.') {
        let at = if let Ok(at) = step.parse() {
            node = &node[3][0][3][1];
            at
        } else {
            let fields = node[3].as_array().unwrap();
            let at = fields.iter().position(|f| f[1] == step).unwrap();
            node = &fields[at];
            at
        };
        value = &mut value[at];
    }
    value
}

fn skill_with(class: &str, path: &str, value: Value) -> (Root, PrefabData) {
    prefab_with(HEAL, class, path, value)
}

pub(super) fn prefab_with(
    skill: &str,
    class: &str,
    path: &str,
    value: Value,
) -> (Root, PrefabData) {
    let mut r = record("skill", skill);
    *nested(component(&mut r, class), path) = value;
    edited(&[SLIME, SABER], "skill", skill, &r)
}

#[track_caller]
pub(super) fn refused(data: &GameData, prefabs: &PrefabData, m: &Member, field: &str) {
    let error = load(data, prefabs, m).err().unwrap();
    let expected = format!("{}.{field}: require", m.character);
    assert!(error.contains(&expected), "{expected}\n{error}");
    let unit = assemble(data, prefabs, m);
    assert_eq!(unit.skill, None);
    let gaps: Vec<_> = unit.unresolved.iter().map(|e| e.to_string()).collect();
    assert!(gaps.iter().any(|gap| gap.contains(&expected)), "{gaps:?}");
}

fn sp(cost: i32, initial: i32, source: SpSource) -> SpConfig {
    SpConfig {
        cost,
        initial,
        source,
        increment: Fp::from(1),
        recovers_during_effect: false,
    }
}

#[test]
fn a_skill_loads_from_its_row_and_its_prefab() {
    let modifier = |attribute, operation, value| Modifier {
        attribute,
        operation,
        value: Fp::from_float(value),
    };
    // 71-p54c.0 #46343-46370: cost 40, state 4, mode 1 and 15 s, 64424509440 raw.
    let heal = |initial, lifetime, atk| SkillConfig {
        sp: sp(40, initial, SpSource::Time),
        cast: SkillCast::Buff(BuffCast {
            automatic: false,
            enters_state: true,
            buff: Buff {
                key: "spot_s_1".into(),
                lifetime: Some(Fp::from_raw(lifetime)),
                modifiers: vec![
                    modifier(Attribute::Atk, Op::Multiplier, atk),
                    modifier(Attribute::BaseAttackTime, Op::Addition, 1.3),
                ],
                flags: vec![],
            },
            mode: Some(1),
        }),
    };
    // 80-p55.2 #942403 and, automatic, #1009487-1009542.
    let guard = |cost, automatic, key: &str, seconds: i32| SkillConfig {
        sp: sp(cost, 0, SpSource::Time),
        cast: SkillCast::Buff(BuffCast {
            automatic,
            enters_state: automatic,
            buff: Buff {
                key: key.into(),
                lifetime: Some(Fp::from(seconds)),
                modifiers: vec![modifier(Attribute::Def, Op::Multiplier, 0.2)],
                flags: vec![],
            },
            mode: automatic.then_some(1),
        }),
    };
    // #902328-902332, #985592-985605; the fourth level of each from the table alone.
    let attack = |sp, prefab: &str, scale, range: Option<&str>| SkillConfig {
        sp,
        cast: SkillCast::Attack {
            prefab: prefab.into(),
            scale: Fp::from_float(scale),
            range_id: range.map(Into::into),
        },
    };
    let shot = |cost, scale| attack(sp(cost, 0, SpSource::Attack), SHOT, scale, None);
    let mend = |initial, scale| {
        let sp = sp(6, initial, SpSource::Hit);
        attack(sp, MEND, scale, Some("x-4"))
    };
    for (m, expected) in [
        (member(SPOT, 0, 0, 1), heal(15, 64_424_509_440, 0.15)),
        (member(SPOT, 0, 0, 7), heal(25, 107_374_182_400, 0.45)),
        (member(BUBBLE, 0, 0, 1), guard(45, false, "multi_def", 35)),
        (
            member(CROISSANT, 0, 0, 1),
            guard(30, true, "moeshd_s_1", 20),
        ),
        (member(STEWARD, 0, 0, 1), shot(5, 1.5)),
        (member(STEWARD, 0, 0, 4), shot(4, 1.7)),
        (member(HUNG, 0, 0, 1), mend(0, 1.)),
        (member(HUNG, 0, 0, 4), mend(1, 1.2)),
    ] {
        let unit = assemble(&MIRROR, &PREFABS, &m);
        assert!(unit.unresolved.is_empty(), "{:?}", unit.unresolved);
        assert_eq!(unit.skill, Some(expected));
        load(&MIRROR, &PREFABS, &m).unwrap();
    }
    assert_eq!(
        assemble(&MIRROR, &PREFABS, &member(SPOT, 0, -1, 0)).skill,
        None
    );
}

#[test]
fn a_value_comes_from_the_board_and_otherwise_from_the_prefab() {
    // Without entries of its own the modifier keeps 0.25 s and the lifetime 2 s.
    let mut r = record("skill", HEAL);
    let ability = component(&mut r, ACTIVE);
    let second = "_buffs.0.attributes.attributeModifiers.1";
    *nested(ability, &format!("{second}.value")) = json!("3e800000");
    *nested(ability, "_buffs.0.lifeTime") = json!("40000000");
    let (_root, prefabs) = edited(&[SLIME, SABER], "skill", HEAL, &r);
    let (_cut, data) = row(|level| {
        level["duration"] = json!(-1.);
        level["spData"]["initSp"] = json!(400);
        // The enum name is compared without case.
        level["blackboard"] = json!([{"key": "ATK", "value": 0.5}]);
    });
    let skill = assemble(&data, &prefabs, &member(SPOT, 0, 0, 1))
        .skill
        .unwrap();
    let SkillCast::Buff(cast) = skill.cast else {
        panic!("Spot casts a buff");
    };
    let values = cast.buff.modifiers.iter().map(|m| m.value.raw_value());
    assert_eq!(values.collect::<Vec<_>>(), [1 << 31, 1 << 30]);
    assert_eq!(cast.buff.lifetime, Some(Fp::from(2)));
    // No more SP than one charge holds.
    assert_eq!(skill.sp.initial, 40);
}

#[test]
fn a_row_that_no_battle_executes_is_refused_by_its_field() {
    let m = member(SPOT, 0, 0, 1);
    for (pointer, value, field) in [
        ("/skillType", json!(0), "skillType Passive"),
        ("/durationType", json!(1), "durationType"),
        ("/spData/spType", json!(0), "spData.spType"),
        // Attacks and hits at once.
        ("/spData/spType", json!(6), "spData.spType"),
        ("/spData/spType", json!(8), "spData.spType"),
        ("/spData/maxChargeTime", json!(2), "spData.maxChargeTime"),
        ("/spData/spCost", json!(0), "spData.spCost"),
        ("/spData/initSp", json!(-1), "spData.initSp"),
        ("/spData/increment", json!(-0.5), "spData.increment"),
        ("/duration", json!(0.), "duration"),
        ("/prefabId", json!("other"), "prefab other"),
    ] {
        let (_root, data) = row(|level| *level.pointer_mut(pointer).unwrap() = value.clone());
        refused(&data, &PREFABS, &m, &format!("{HEAL} level 1 {field}"));
    }
    for (entry, value) in [
        ("skill_max_trigger_time", json!({"value": 2})),
        ("skill_cost_min_sp", json!({"value": 5})),
        ("atk", json!({"valueStr": "x"})),
    ] {
        let (_root, data) = row(|level| {
            let mut value = value.clone();
            value["key"] = json!(entry);
            level["blackboard"] = json!([value]);
        });
        let field = format!("{HEAL} level 1 blackboard[{entry}]");
        refused(&data, &PREFABS, &m, &field);
    }
}

#[test]
fn a_prefab_that_no_battle_executes_is_refused_by_its_field() {
    let m = member(SPOT, 0, 0, 1);
    let r = record("skill", HEAL);
    let mut objects = r.as_array().unwrap().iter();
    let local = json!([0, objects.find(|o| o[1] == ACTIVE).unwrap()[0]]);
    let own = |path: &str| format!("_buffs.0.{path}");
    let first = own("attributes.attributeModifiers.0");
    let mut two = record("skill", HEAL);
    let buff = nested(component(&mut two, ACTIVE), "_buffs.0").clone();
    for (class, path, value) in [
        (CAST, "_maxTriggerTime".to_owned(), json!(1)),
        (CAST, "_hidden".into(), json!(1)),
        (CAST, "_playSkillBeginAnim".into(), json!(1)),
        (CAST, "_extraAbilities".into(), json!([local])),
        (CAST, "_trigger".into(), local.clone()),
        (CAST, "_availableValidator".into(), local.clone()),
        (CAST, "_defaultModeIndex".into(), json!(1)),
        (ACTIVE, "_passiveBuffs".into(), json!([buff])),
        (ACTIVE, "_preDelay".into(), json!("3f800000")),
        (ACTIVE, "_metadata.blackboardPrefix".into(), json!("x.")),
        (ACTIVE, "_buffs".into(), json!([buff, buff])),
        (ACTIVE, own("templateKey"), json!("switch_mode_restart_fsm")),
        (ACTIVE, own("lifeTimeType"), json!(0)),
        (ACTIVE, own("overrideType"), json!(1)),
        (ACTIVE, own("blackboard"), json!([])),
        (ACTIVE, own("blackboard"), json!([["mode", "3fc00000", ""]])),
        (ACTIVE, own("attributes.abnormalFlags"), json!([0])),
        // Two flags are no null reference.
        (ACTIVE, own("attributes.abnormalFlags"), json!([11, 0])),
        (ACTIVE, format!("{first}.attributeType"), json!(20)),
        (
            ACTIVE,
            format!("{first}.fetchBaseValueFromSourceEntity"),
            json!(1),
        ),
    ] {
        let (_root, prefabs) = skill_with(class, &path, value);
        let class = class.rsplit('.').next().unwrap();
        // Below the buff the path names the field alone.
        let path = match path.strip_prefix("_buffs.0.") {
            Some(path) => format!("_buffs[0].{}", path.rsplit('.').next().unwrap()),
            None => path,
        };
        let field = format!("{HEAL} level 1 prefab {HEAL} {class}.{path}");
        refused(&MIRROR, &prefabs, &m, &field);
    }
}

#[test]
fn a_replacement_row_or_prefab_that_no_battle_executes_is_refused_by_its_field() {
    let entry = |key: &str, value: Value| json!([{"key": key, "value": value}]);
    let row_cases = [
        (STEWARD, SHOT, "/skillType", json!(1), "skillType Manual"),
        (STEWARD, SHOT, "/duration", json!(1.), "duration"),
        (
            STEWARD,
            SHOT,
            "/blackboard",
            entry("times", json!(2)),
            "blackboard[times]",
        ),
        // The scale of the other ability.
        (
            HUNG,
            MEND,
            "/blackboard",
            entry("atk_scale", json!(2)),
            "blackboard[atk_scale]",
        ),
        (
            HUNG,
            MEND,
            "/blackboard",
            entry("heal_scale", json!(-1)),
            "blackboard[heal_scale]",
        ),
        (HUNG, MEND, "/rangeId", json!(null), "rangeId"),
        (
            HUNG,
            MEND,
            "/spData/maxChargeTime",
            json!(2),
            "spData.maxChargeTime",
        ),
    ];
    for (character, id, pointer, value, field) in row_cases {
        let (_root, data) = row_of(id, |l| *l.pointer_mut(pointer).unwrap() = value.clone());
        let m = member(character, 0, 0, 1);
        refused(&data, &PREFABS, &m, &format!("{id} level 1 {field}"));
    }

    let ranged = "Torappu.Battle.Abilities.RangedAttack";
    let heals = "Torappu.Battle.Abilities.RangedHeal";
    let selector = "Torappu.Battle.AdvancedSelector";
    let trigger = "ReplacementSkill._trigger";
    let null = json!([0, 0]);
    let mut r = record("skill", MEND);
    let own = component(&mut r, selector)[0].clone();
    for (character, id, class, path, value, field) in [
        (
            STEWARD,
            SHOT,
            REPLACE,
            "_maxTriggerTime",
            json!(1),
            "ReplacementSkill._maxTriggerTime",
        ),
        (
            HUNG,
            MEND,
            REPLACE,
            "_cancelIfSearchTargetFailed",
            json!(1),
            "ReplacementSkill._cancelIfSearchTargetFailed",
        ),
        (
            STEWARD,
            SHOT,
            REPLACE,
            "_recoverSpIfTargetDead",
            json!(0),
            "ReplacementSkill._recoverSpIfTargetDead",
        ),
        // No trigger, but the parts of one; and a selector in the place of one.
        (
            HUNG,
            MEND,
            REPLACE,
            "_trigger",
            null,
            "Torappu.Battle.AutoLoadBoxRange",
        ),
        (HUNG, MEND, REPLACE, "_trigger", json!([0, own]), trigger),
        (
            HUNG,
            MEND,
            selector,
            "_postFilter",
            json!(4),
            "ReplacementSkill._trigger._postFilter",
        ),
        (
            STEWARD,
            SHOT,
            ranged,
            "_atkScaleKey",
            json!("x"),
            "RangedAttack._atkScaleKey",
        ),
        (
            STEWARD,
            SHOT,
            ranged,
            "_damageType",
            json!(1),
            "RangedAttack._damageType",
        ),
        // That of his own attack.
        (
            STEWARD,
            SHOT,
            ranged,
            "_projectileKey",
            json!("projectile_magic_ball"),
            "RangedAttack._projectileKey",
        ),
        (
            HUNG,
            MEND,
            heals,
            "_projectileKey",
            json!("projectile_spot"),
            "RangedHeal._projectileKey",
        ),
        (
            HUNG,
            MEND,
            heals,
            "_metadata.blackboardPrefix",
            json!("x."),
            "RangedHeal._metadata.blackboardPrefix",
        ),
    ] {
        let (_root, prefabs) = prefab_with(id, class, path, value);
        let field = format!("{id} level 1 prefab {id} {field}");
        refused(&MIRROR, &prefabs, &member(character, 0, 0, 1), &field);
    }

    // What only the animations of the operator decide.
    for (class, path, field) in [
        (ranged, "_animKey", format!("{STEWARD}.None")),
        (
            ranged,
            "_endAnimKey",
            format!("{STEWARD}.{SHOT}._endAnimKey"),
        ),
    ] {
        let (_root, prefabs) = prefab_with(SHOT, class, path, json!("None"));
        let error = load(&MIRROR, &prefabs, &member(STEWARD, 0, 0, 1)).err();
        let error = error.unwrap();
        assert!(error.contains(&format!("{field}: require")), "{error}");
    }
}

/// An end animation can start before the event of the attack once a buff changes the attack time, which
/// `add_buff` refuses. No buff of a skill can do that: an operator does not load if his skill uses a
/// mode with one or has one itself.
#[test]
fn an_end_animation_after_the_attack_of_an_operator_is_refused() {
    let ends = |record, class| no_pre(record, class, ["Attack", "Attack", "Idle"]);
    let spot = member(SPOT, 0, 0, 1);
    let time = |m: &Modifier| m.attribute == Attribute::BaseAttackTime;
    let SkillCast::Buff(cast) = assemble(&MIRROR, &PREFABS, &spot).skill.unwrap().cast else {
        panic!("Spot casts a buff");
    };
    assert!(cast.mode == Some(1) && cast.buff.modifiers.iter().any(time));
    let rule = "NoPreOneshotAnimation: require at most one, on an enemy";
    for class in [MELEE, "Torappu.Battle.Abilities.RangedHeal"] {
        let r = ends(record("character", SPOT), class);
        let (_root, prefabs) = edited(&[SLIME, SABER], "character", SPOT, &r);
        let error = load(&MIRROR, &prefabs, &spot).err().unwrap();
        let expected = format!("{SPOT}._attack.{rule}");
        assert!(error.contains(&expected), "{class}\n{error}");
    }
    let r = ends(
        record("skill", SHOT),
        "Torappu.Battle.Abilities.RangedAttack",
    );
    let (_root, prefabs) = edited(&[SLIME, SABER], "skill", SHOT, &r);
    let field =
        format!("{SHOT} level 1 prefab {SHOT} Torappu.Battle.Abilities.NoPreOneshotAnimation");
    refused(&MIRROR, &prefabs, &member(STEWARD, 0, 0, 1), &field);
}

/// The scale is a factor of each ability, and the entry `duration` of a row, 0, is no cooldown.
#[test]
fn the_scale_of_a_replacement_defaults_to_one() {
    let (_root, data) = row_of(SHOT, |level| level["blackboard"] = json!([]));
    let skill = assemble(&data, &PREFABS, &member(STEWARD, 0, 0, 1)).skill;
    let SkillCast::Attack { scale, .. } = skill.unwrap().cast else {
        panic!("Steward casts an attack");
    };
    assert_eq!(scale, Fp::from(1));
}

#[test]
fn the_other_exported_skills_are_refused_by_name() {
    let prefab = |id: &str, field: &str| format!("{id} level 1 prefab {id} {field}");
    let abilities = "Torappu.Battle.Abilities";
    for (character, field) in [
        (
            BUBBLE,
            prefab(
                "skchr_bubble_2",
                &format!("{abilities}.ThreePartChannelingAnimation"),
            ),
        ),
        (
            HUNG,
            prefab("skchr_hmau_2", "ActiveBuffAbility._waitForAttackEvent"),
        ),
    ] {
        let unit = assemble(&MIRROR, &PREFABS, &member(character, 1, 1, 1));
        assert_eq!(unit.skill, None);
        let gaps: Vec<_> = unit.unresolved.iter().map(|e| e.to_string()).collect();
        let expected = format!("{character}.{field}: require");
        assert!(gaps.iter().any(|gap| gap.contains(&expected)), "{gaps:?}");
        // Without its skill the operator loads.
        load(&MIRROR, &PREFABS, &member(character, 0, -1, 0)).unwrap();
    }
}

/// ReplacementSkillFixed (2A70DBC, 2A70E90) registers ahead otherwise; no exported skill has it.
#[test]
fn another_replacement_class_is_refused_by_name() {
    let class = "Torappu.Battle.ReplacementSkillFixed";
    let mut r = record("skill", SHOT);
    component(&mut r, REPLACE)[1] = json!(class);
    let root = exported(&[SLIME, SABER], |kind, key| {
        ((kind, key) == ("skill", SHOT)).then(|| r.clone())
    });
    let mut schema = read(&format!("{PREFAB_DIR}/schema.json"));
    let types = schema.as_array_mut().unwrap();
    let at = types.iter().position(|t| t["type"] == REPLACE).unwrap();
    let mut other = types[at].clone();
    other["type"] = json!(class);
    types.insert(at + 1, other);
    let text = schema.to_string();
    std::fs::write(root.0.join("schema.json"), &text).unwrap();
    let mut manifest = read(root.0.join("manifest.json").to_str().unwrap());
    manifest["schema"] = json!(format!("{:016x}", fnv1a64(text.as_bytes())));
    export::save(&root, &manifest);
    let prefabs = PrefabData::open(&root.0).unwrap();
    let field = format!("{SHOT} level 1 prefab {SHOT} {class}");
    refused(&MIRROR, &prefabs, &member(STEWARD, 0, 0, 1), &field);
}

/// Converting a squad throws for a locked skill (2BD89CC-9C40).
#[test]
fn a_skill_that_the_phase_or_level_locks_is_refused() {
    let unlock = |m: &Member| {
        let unit = MIRROR.assemble(&PREFABS, UnitRef::Member(m));
        unit.map(|_| ()).map_err(|e| e.to_string())
    };
    let rule = "squad[1].skill: require a skill that the phase and level of the member unlock";
    // Bubble's second skill needs phase 1, and a level above 7 phase 2.
    for (phase, skill, level, unlocked) in [
        (0, 0, 7, true),
        (0, 1, 1, false),
        (1, 1, 7, true),
        (1, 1, 8, false),
        (1, 0, 10, false),
        (2, 1, 8, true),
        (2, 1, 10, true),
    ] {
        match unlock(&member(BUBBLE, phase, skill, level)) {
            Ok(()) => assert!(unlocked, "{phase} {skill} {level}"),
            Err(e) => assert!(!unlocked && e.contains(rule), "{e}"),
        }
    }
    let error = load(&MIRROR, &PREFABS, &member(BUBBLE, 0, 1, 1)).err();
    assert!(error.unwrap().contains(rule));
}

#[test]
fn the_skill_sets_the_sp_rate_of_the_panel() {
    let rate = |data: &GameData, m: &Member| {
        let run = load(data, &PREFABS, m).unwrap();
        let mut battle = replay::recorded(Arc::new(run), 0);
        replay::advance_to(&mut battle, 160);
        let records = battle.trace().unwrap();
        let operator = records.iter().find_map(|r| match r.event {
            Event::Preset { uid, .. } => Some(uid),
            _ => None,
        });
        let mut panels = records.iter().filter_map(|r| match &r.event {
            Event::Init { uid, slots } if Some(*uid) == operator => Some(slots),
            _ => None,
        });
        panels.next().unwrap().0[14]
    };
    for (increment, raw) in [(1., 1_i64 << 32), (0.5, 1 << 31), (0., 0)] {
        let (_root, data) = row(|level| level["spData"]["increment"] = json!(increment));
        assert_eq!(rate(&data, &member(SPOT, 0, 0, 1)), raw);
        assert_eq!(rate(&data, &member(SPOT, 0, -1, 0)), 1 << 32);
    }
    // Static evidence only, 452BB78-BD4 and 27BCC24-84: an increment for an event is no rate.
    for (character, skill) in [(HUNG, MEND), (STEWARD, SHOT)] {
        let (_root, data) = row_of(skill, |level| level["spData"]["increment"] = json!(1.5));
        let m = member(character, 0, 0, 1);
        let config = assemble(&data, &PREFABS, &m).skill.unwrap();
        assert_eq!(config.sp.increment.raw_value(), 6_442_450_944);
        assert_eq!(rate(&data, &m), 1 << 32, "{character}");
    }
}

#[test]
fn the_skill_prefab_decides_which_modes_take_the_range_of_the_skill() {
    let ranges = |fields: &[(&str, Value)], id: Value| {
        let mut r = record("skill", HEAL);
        for (name, value) in fields {
            *field(component(&mut r, CAST), name) = value.clone();
        }
        let (_root, prefabs) = edited(&[SLIME, SABER], "skill", HEAL, &r);
        let (_cut, data) = row(|level| level["rangeId"] = id.clone());
        let unit = assemble(&data, &prefabs, &member(SPOT, 0, 0, 1));
        let taken = unit.modes.into_iter().map(|m| m.range_id.is_some());
        <[bool; 2]>::try_from(taken.collect::<Vec<_>>()).unwrap()
    };
    let (index, extra) = ("_rangeIdModeIndex", "_extraRangeIdModeIndices");
    let usage = "_rangeIdUsageType";
    let id = json!("x-4");
    for (fields, taken) in [
        (vec![], [false, true]),
        // A negative index names no mode, unlike that of the attack entries.
        (vec![(index, json!(-1))], [false, false]),
        (vec![(index, json!(0))], [true, false]),
        (vec![(index, json!(0)), (extra, json!([1]))], [true, true]),
        // TALENT and GENERAL_ABILITY without ATTACK_OR_COMBAT.
        (vec![(usage, json!(5))], [false, false]),
        (vec![(usage, json!(2))], [false, true]),
    ] {
        assert_eq!(ranges(&fields, id.clone()), taken, "{fields:?}");
    }
    for own in [json!(null), json!("")] {
        assert_eq!(ranges(&[], own), [false, false]);
    }
}

#[test]
fn modes_that_share_a_trigger_need_one_range() {
    let mut r = record("character", SPOT);
    let trigger = field(mode0(&mut r), "_attackTrigger").clone();
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let unit = objects.find(|o| o[1] == "Torappu.Battle.Character");
    let second = field(unit.unwrap(), "_modes")[1][1].clone();
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let mode = objects.find(|o| o[0] == second).unwrap();
    *field(mode, "_attackTrigger") = trigger;
    let (_root, prefabs) = edited(&[SLIME, SABER], "character", SPOT, &r);
    let error = load(&MIRROR, &prefabs, &member(SPOT, 0, 0, 1)).err();
    let error = error.unwrap();
    let expected = format!("{SPOT}._modes[1]._attackTrigger: require one range");
    assert!(error.contains(&expected), "{error}");
    // Without the skill both have the range of the operator.
    load(&MIRROR, &prefabs, &member(SPOT, 0, -1, 0)).unwrap();
}

/// The template that a buff names for its mode, read as those of the talents are.
#[test]
fn a_template_that_switches_modes_otherwise_is_refused_by_its_field() {
    let (root, _) = row(|_| {});
    let m = member(SPOT, 0, 0, 1);
    let file = root.0.join(TEMPLATES);
    let original = read(file.to_str().unwrap());
    let error = |table: &Value| {
        std::fs::write(&file, table.to_string()).unwrap();
        let error = load(&GameData::open(&root.0).unwrap(), &PREFABS, &m).err();
        error.map(|e| e.to_string())
    };
    assert_eq!(error(&original), None);
    let events = "/switch_mode/eventToActions";
    let node = original["switch_mode"]["eventToActions"]["ON_BUFF_START"][0].clone();
    for (path, value, field) in [
        (
            "ON_BUFF_START/0/$type",
            json!("Other"),
            "ON_BUFF_START[0].$type",
        ),
        ("ON_BUFF_START", json!(null), "ON_BUFF_START"),
        (
            "ON_BUFF_START",
            json!([node, null]),
            "ON_BUFF_START[1].$type",
        ),
        // That of the start does not restore the default mode.
        (
            "ON_BUFF_FINISH",
            json!([node]),
            "ON_BUFF_FINISH[0]._restoreDefault",
        ),
        (
            "ON_BUFF_START/0/_targetType",
            json!("SOURCE"),
            "ON_BUFF_START[0]._targetType",
        ),
        (
            "ON_BUFF_START/0/_restartFSM",
            json!(true),
            "ON_BUFF_START[0]._restartFSM",
        ),
        (
            "ON_BUFF_START/0/_restoreDefault",
            json!(true),
            "ON_BUFF_START[0]._restoreDefault",
        ),
        (
            "ON_BUFF_START/0/_loadModeFromBlackboard",
            json!(false),
            "ON_BUFF_START[0]._loadModeFromBlackboard",
        ),
        (
            "ON_BUFF_FINISH/0/_targetType",
            json!("SOURCE"),
            "ON_BUFF_FINISH[0]._targetType",
        ),
        (
            "ON_BUFF_FINISH/0/_restartFSM",
            json!(true),
            "ON_BUFF_FINISH[0]._restartFSM",
        ),
        (
            "ON_BUFF_FINISH/0/_restoreDefault",
            json!(false),
            "ON_BUFF_FINISH[0]._restoreDefault",
        ),
    ] {
        let mut table = original.clone();
        *table.pointer_mut(&format!("{events}/{path}")).unwrap() = value;
        let error = error(&table).unwrap_or_else(|| panic!("{path} is accepted"));
        let expected =
            format!("{HEAL} level 1 template switch_mode.eventToActions.{field}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
    let mut table = original.clone();
    table["switch_mode"]["eventToActions"]["ON_TAKE_DAMAGE"] = json!([node]);
    let found = error(&table).unwrap();
    assert!(
        found.contains("switch_mode.eventToActions.ON_TAKE_DAMAGE: require"),
        "{found}"
    );
    table.as_object_mut().unwrap().remove("switch_mode");
    let found = error(&table).unwrap();
    assert!(
        found.contains("template switch_mode: require a template"),
        "{found}"
    );
}

/// Each list runs as it is: a second switch to the same mode does nothing, without one at the start the
/// mode does not change, and without one at the finish it stays.
#[test]
fn the_mode_of_a_skill_changes_with_the_nodes_of_its_buff_alone() {
    let (root, _) = row(|_| {});
    let file = root.0.join(TEMPLATES);
    let original = read(file.to_str().unwrap());
    // The mode while the buff of the cast at F931 lasts, and after its 15 s.
    let modes = |event: &str, count: usize| {
        let mut table = original.clone();
        let list = &mut table["switch_mode"]["eventToActions"][event];
        *list = json!(vec![list[0].clone(); count]);
        std::fs::write(&file, table.to_string()).unwrap();
        let data = GameData::open(&root.0).unwrap();
        [1000, 1500].map(|end| {
            let mut b = play(&data, &[(180, 0), (931, 2)], end);
            let (spot, _) = b.operators().next().unwrap();
            usize::from(!b.switch_mode(spot, 1).unwrap())
        })
    };
    for (event, count, expected) in [
        ("ON_BUFF_START", 1, [1, 0]),
        ("ON_BUFF_START", 2, [1, 0]),
        ("ON_BUFF_START", 0, [0, 0]),
        ("ON_BUFF_FINISH", 2, [1, 0]),
        ("ON_BUFF_FINISH", 0, [1, 1]),
    ] {
        assert_eq!(modes(event, count), expected, "{event} {count}");
    }
}

/// What decides which buffs a projectile puts on whom it hits, and which it takes back.
#[test]
fn a_projectile_that_handles_buffs_otherwise_is_refused_by_its_field() {
    const ARROW: &str = "projectile_arrow";
    let flags = [
        "_detachBuffsWhenTargetLeave",
        "_detachAllBuffsWhenStopped",
        "_onlyAddBuffsToTraceTarget",
        "_onlyAddBuffsToTargetOnce",
        "_dontAddBuffs",
        "_excludeAttachments",
        "_useSelfBlackboard",
        "_useExtraBuffsWhenStopHit",
        "_addExtraBuffsWhenReached",
        "_detachAllExtraBuffsWhenStopped",
    ];
    let mut cases = flags.map(|field| (field, json!(1))).to_vec();
    cases.push(("_extraBuffsInTheEnd", json!([[]])));
    let class = "Torappu.Battle.SimpleProjectile";
    let mut whole = record("projectile", ARROW);
    let controller = nested(component(&mut whole, class), "_actionController");
    assert_eq!(controller.as_array().unwrap().len(), cases.len());
    for (field, value) in cases {
        let mut r = record("projectile", ARROW);
        *nested(
            component(&mut r, class),
            &format!("_actionController.{field}"),
        ) = value;
        let (_root, prefabs) = edited(&[SLIME, SABER], "projectile", ARROW, &r);
        let error = load(&MIRROR, &prefabs, &member(RANG, 0, -1, 0));
        let error = error.err().unwrap();
        let expected = format!("{RANG}._actionController.{field}: require");
        assert!(error.contains(&expected), "{expected}\n{error}");
    }
}

#[test]
fn a_skill_whose_mode_no_run_executes_is_refused() {
    let m = member(SPOT, 0, 0, 1);
    let (_root, prefabs) = skill_with(
        ACTIVE,
        "_buffs.0.blackboard",
        json!([["mode", "40000000", ""]]),
    );
    let error = load(&MIRROR, &prefabs, &m).err().unwrap();
    assert!(
        error.contains("squad[1].skill mode 2: no such mode: require"),
        "{error}"
    );
    // The attack of Bubble's second mode has no animation of its own.
    let mut r = record("skill", "skcom_def_up");
    let ability = component(&mut r, ACTIVE);
    *nested(ability, "_buffs.0.templateKey") = json!("switch_mode");
    *nested(ability, "_buffs.0.blackboard") = json!([["mode", "3f800000", ""]]);
    let (_root, prefabs) = edited(&[SLIME, SABER], "skill", "skcom_def_up", &r);
    let error = load(&MIRROR, &prefabs, &member(BUBBLE, 0, 0, 1))
        .err()
        .unwrap();
    let mode = format!("{BUBBLE}._attack._animKey: require an animation key");
    assert!(
        error.contains("squad[1].skill mode 1:") && error.contains(&mode),
        "{error}"
    );
}

#[test]
fn a_skill_operation_needs_a_member_with_a_manual_skill() {
    let run = |m: Member, op| {
        let mut input = squad(&m);
        let mut cast = input.operations[0];
        (cast.op, cast.stamp) = (op, 20f32.to_bits());
        input.operations.push(cast);
        let run = Run::load(&MIRROR, ID, &PREFABS, &input);
        run.map(|_| ()).map_err(|e| e.to_string())
    };
    for character in [SPOT, RANG] {
        let error = run(member(character, 0, -1, 0), 2).unwrap_err();
        let expected = "operation.op: require a member with a manual skill for SKILL (2)";
        assert!(error.contains(expected), "{error}");
    }
    for character in [SPOT, BUBBLE] {
        run(member(character, 0, 0, 1), 2).unwrap();
    }
    let other = run(member(SPOT, 0, 0, 1), 3).unwrap_err();
    let expected = "operation.op: require SPAWN (0), WITHDRAW (1) or SKILL (2)";
    assert!(other.contains(expected), "{other}");
    // Native refuses it for an automatic skill in each tick (2A541AC).
    for character in [CROISSANT, HUNG] {
        let auto = run(member(character, 0, 0, 1), 2).unwrap_err();
        assert!(
            auto.contains("operation.op: require a member with a manual skill"),
            "{auto}"
        );
    }
}

/// Plays `ops`, each a frame and a code, of one Spot until `end`.
fn play(data: &GameData, ops: &[(u32, u8)], end: u32) -> BattleController {
    let mut input = squad(&member(SPOT, 0, 0, 1));
    let spawn = input.operations[0];
    let operation = |&(frame, op): &(u32, u8)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        ..spawn
    };
    input.operations = ops.iter().map(operation).collect();
    let run = Run::load(data, ID, &PREFABS, &input).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, end);
    battle
}

fn casts(battle: &BattleController) -> Vec<(u32, Option<Phase>)> {
    let records = battle.trace().unwrap().iter();
    let cast = |r: &&Record| matches!(r.event, Event::Skill { .. });
    records.filter(cast).map(|r| (r.frame, r.phase)).collect()
}

/// Deployed at F180 it has 40 SP in the update of F931 (71-p54c battle 0 #43724), 751 frames later.
/// 80-p55 battle 1 refuses such a request four times and casts in the frame of the last point
/// (#541287-541897).
#[test]
fn a_request_is_refused_without_a_trace_until_the_sp_are_there() {
    let input = Some(Phase::PlayerOrReplayInput);
    for (deploy, request, cast) in [
        // Before the deployment, and with SP to spare.
        (180, 170, 931),
        (180, 940, 940),
        // The first try, retries at both parities and the last frame of one window from F901 on: a
        // tick that does not ask misses its own case.
        (150, 901, 901),
        (164, 901, 915),
        (179, 901, 930),
        (180, 901, 931),
    ] {
        let mut ops = vec![(deploy, 0), (request, 2)];
        ops.sort_unstable();
        let (mut b, mut control) = (play(&MIRROR, &ops, 149), play(&MIRROR, &[(deploy, 0)], 149));
        while b.fixed_frame_cnt() < cast - 1 {
            for battle in [&mut b, &mut control] {
                battle.on_tick(|_, _| {});
            }
            // Not on the field yet, or short of SP: every tick refuses it and changes nothing.
            let frame = b.fixed_frame_cnt();
            assert!(b.trace() == control.trace(), "{cast} F{frame}");
            let costs = [&b, &control].map(|b| b.game().unwrap().cost());
            assert_eq!(costs[0], costs[1], "{cast} F{frame}");
        }
        replay::advance_to(&mut b, cast + 60);
        assert_eq!(casts(&b), [(cast, input)]);
    }
}

#[test]
fn the_rate_of_the_row_decides_when_the_sp_come() {
    // At 80 a second two or three come in one tick, and what is above the cost is lost.
    let rates = [
        (1., Some(270)),
        (0.5, Some(360)),
        (0., None),
        (80., Some(190)),
    ];
    for (increment, cast) in rates {
        let (_root, data) = row(|level| {
            (level["spData"]["spCost"], level["spData"]["initSp"]) = (json!(3), json!(0));
            level["spData"]["increment"] = json!(increment);
        });
        let b = play(&data, &[(180, 0), (190, 2)], 600);
        let seen = b.trace().unwrap().iter().filter_map(|r| match r.event {
            Event::Skill { sp, .. } => Some((r.frame, sp)),
            _ => None,
        });
        let expected = cast.map(|frame| (frame, 3 << 32));
        assert_eq!(
            seen.collect::<Vec<_>>(),
            Vec::from_iter(expected),
            "{increment}"
        );
    }
}

/// SpController takes all the points of a tick at once (27C686C, 27C6894), and only the first of
/// them comes by the tolerance. Of 80 a second, 53687091 raw each, the third tick leaves 408 raw to
/// the eighth, which a loop over single points would grant one frame early.
#[test]
fn a_point_that_is_almost_due_waits_for_the_next_tick() {
    let (_root, data) = row(|level| {
        (level["spData"]["spCost"], level["spData"]["initSp"]) = (json!(8), json!(0));
        level["spData"]["increment"] = json!(80);
    });
    let b = play(&data, &[(180, 0), (183, 2)], 200);
    let input = Some(Phase::PlayerOrReplayInput);
    assert_eq!(casts(&b), [(184, input)]);
}
