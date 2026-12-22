mod common;

use arknights_sim::stage::{
    Assembly, BlackboardValue as V, EnemyLayer, GameData, GridPosition, Input, LoadError, Member,
    Operation, Parameter, Parameters, Run, SlotParameters, Source, UnitRef,
};
use common::{CUT, DB, ID, MIRROR, PREFABS, Root, SLIME};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, LazyLock};

const SPOT: &str = "char_284_spot";
const SILVERASH: &str = "char_172_svrash";
const CHARS: &str = "excel/character_table.json";
const SKILLS: &str = "excel/skill_table.json";
const SKILL: &str = "skchr_spot_1";

static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(Path::new("data").join(file)).unwrap())
            .unwrap()
    };
    let mut cut = CUT.clone();
    cut[CHARS][SPOT] = read(CHARS)[SPOT].take();
    cut[SKILLS][SKILL] = read(SKILLS)[SKILL].take();
    for table in ["excel/favor_table.json", "excel/range_table.json"] {
        cut[table] = read(table);
    }
    cut
});

fn spot(phase: usize, level: i32, skill_level: i32) -> Member {
    Member {
        card: 1,
        character: SPOT.into(),
        phase,
        level,
        favor: 0,
        potential: 0,
        skill: if skill_level == 0 { -1 } else { 0 },
        skill_level,
    }
}

fn with_data<T>(cut: &Value, f: impl FnOnce(&GameData) -> T) -> T {
    let root = Root::write(cut);
    f(&GameData::open(&root.0).unwrap())
}

fn assemble(data: &GameData, m: &Member) -> Assembly<'static> {
    data.assemble(&PREFABS, UnitRef::Member(m)).unwrap()
}

fn enemy(key: &str) -> Assembly<'static> {
    let unit = UnitRef::Enemy { key, level: 0 };
    let unit = MIRROR.assemble(&PREFABS, unit).unwrap();
    assert!(unit.unresolved.is_empty(), "{:?}", unit.unresolved);
    unit
}

fn load(data: &GameData, m: &Member) -> Result<Run, String> {
    let input = Input {
        squad: vec![m.clone()],
        operations: vec![Operation {
            stamp: 1f32.to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row: 3, col: 5 },
            direction: 0,
        }],
    };
    Run::load(data, ID, &PREFABS, &input).map_err(|e| e.to_string())
}

fn pairs(parameters: &[Parameter]) -> Vec<(&str, V)> {
    let pair = |p: &'_ Parameter| p.value.clone();
    parameters.iter().map(|p| (&*p.key, pair(p))).collect()
}

fn received(slot: &Option<SlotParameters>) -> Vec<(&str, V)> {
    let slot = slot.as_ref().unwrap();
    assert_eq!(slot.undecided, []);
    pairs(&slot.received)
}

fn class(name: &str) -> &str {
    name.rsplit('.').next().unwrap()
}

/// `(combat, attack, trigger, selector)` classes of each mode.
fn diagram<'a>(unit: &Assembly<'a>) -> Vec<[Option<&'a str>; 4]> {
    let mode = |m: &arknights_sim::stage::AssembledMode<'a>| {
        let d = m.definition;
        let trigger = d.trigger.as_ref();
        let selector = trigger.and_then(|t| t.selector.as_ref());
        [
            d.combat.as_ref().map(|a| class(&a.class)),
            d.attack.as_ref().map(|a| class(&a.class)),
            trigger.map(|t| class(&t.class)),
            selector.map(|s| class(&s.class)),
        ]
    };
    unit.modes.iter().map(mode).collect()
}

fn skill_board(entries: Value) -> Value {
    let mut cut = FIXTURE.clone();
    cut[SKILLS][SKILL]["levels"][0]["blackboard"] = entries;
    cut
}

#[test]
fn spot_assembles_into_the_diagram_of_the_requirements() {
    let mut m = spot(1, 55, 7);
    m.potential = 4;
    let unit = assemble(&MIRROR, &m);
    assert!(unit.unresolved.is_empty());
    assert_eq!(
        diagram(&unit),
        [
            [
                None,
                Some("MeleeAttack"),
                Some("SelectorTrigger"),
                Some("BlockedOrAdvancedSelector")
            ],
            [
                None,
                Some("RangedHeal"),
                Some("SelectorTrigger"),
                Some("AdvancedSelector")
            ],
        ]
    );
    let Parameters::Member(p) = &unit.parameters else {
        panic!("Spot is a member");
    };
    let skill = p.skill.as_ref().unwrap();
    assert_eq!(
        (skill.duration, skill.range_id.as_deref()),
        (25., Some("x-4"))
    );
    assert_eq!(skill.prefab_key.as_deref(), Some(SKILL));
    assert_eq!(
        skill.board.blackboard.entries(),
        [
            ("atk".to_owned(), V::Number(0.45)),
            ("base_attack_time".to_owned(), V::Number(1.3)),
            ("duration".to_owned(), V::Number(25.))
        ]
    );
    let [talent] = &unit.talents[..] else {
        panic!("Spot has one talent component");
    };
    assert_eq!(class(&talent.definition.class), "Talent");
    let ability = talent.definition.ability.as_ref().unwrap();
    assert_eq!(class(&ability.class), "PassiveAttachmentAbility");
    assert_eq!(
        (&*talent.definition.key, talent.definition.mode),
        ("1", None)
    );
    assert_eq!(
        pairs(&talent.received),
        [("prob", V::Number(0.25)), ("duration", V::Number(3.))]
    );
    let source = Source::Talent {
        character: SPOT.into(),
        talent: 0,
        candidate: 3,
    };
    assert!(talent.received.iter().all(|p| p.source == source));
    // Neither board addresses the attack ability.
    for mode in &unit.modes {
        assert!(mode.combat.is_none());
        assert_eq!(received(&mode.attack), []);
    }
    assert!(unit.modes[0].unsupported.is_none());
    let error = unit.modes[1].unsupported.as_ref().unwrap().to_string();
    assert!(
        error.contains("char_284_spot._modes[1]._attack Torappu.Battle.Abilities.RangedHeal"),
        "{error}"
    );
}

#[test]
fn enemy_slots_keep_their_references() {
    let trigger = Some("SelectorTrigger");
    let selector = Some("AdvancedSelector");
    let (melee, ranged) = (Some("MeleeAttack"), Some("RangedAttack"));
    for (key, slots, shared) in [
        (SLIME, [melee, None, None, None], false),
        (
            "enemy_1028_mocock",
            [ranged, ranged, trigger, selector],
            true,
        ),
        (
            "enemy_1003_ncbow_2",
            [melee, ranged, trigger, selector],
            false,
        ),
        (
            "enemy_10011_sgshot",
            [ranged, ranged, trigger, selector],
            false,
        ),
    ] {
        let unit = enemy(key);
        assert_eq!(diagram(&unit), [slots], "{key}");
        let d = unit.modes[0].definition;
        assert_eq!(d.combat == d.attack, shared, "{key}");
    }
}

#[test]
fn silverash_names_both_missing_prefabs() {
    let m = Member {
        character: SILVERASH.into(),
        skill: 2,
        ..spot(2, 90, 10)
    };
    let unit = assemble(&MIRROR, &m);
    assert!(unit.modes.is_empty() && unit.talents.is_empty());
    let Parameters::Member(p) = &unit.parameters else {
        panic!("Silverash is a member");
    };
    let board = &p.skill.as_ref().unwrap().board.blackboard;
    assert_eq!(board.get("attack@max_target"), Some(&V::Number(6.)));
    let [unit, skill] = &unit.unresolved[..] else {
        panic!("{:?}", unit.unresolved);
    };
    let (unit, skill) = (unit.to_string(), skill.to_string());
    assert!(unit.contains("char_172_svrash: require") && unit.contains("prefab"));
    assert!(
        skill.contains("skchr_svrash_3 level 10 prefab skchr_svrash_3: require the skill prefab"),
        "{skill}"
    );
}

#[test]
fn skill_attack_entries_stay_undecided_without_the_skill_prefab() {
    let source = Source::Skill {
        id: SKILL.into(),
        level: 1,
    };
    let number = |key: &str, value| (json!({"key": key, "value": value}), key.to_owned());
    let (attack, _) = number("attack@Max_Target", 6);
    // The prefix is case-sensitive, and stripped keys are stored in lower case.
    let (other, _) = number("Attack@other", 1);
    let max = ("max_target", V::Number(6.));
    for (entries, expected) in [
        (json!([attack, other]), vec![max]),
        (
            json!([{"key": "attack@duration", "value": 2}]),
            vec![("duration", V::Number(2.))],
        ),
    ] {
        with_data(&skill_board(entries), |data| {
            let unit = assemble(data, &spot(0, 1, 1));
            for mode in &unit.modes {
                let slot = mode.attack.as_ref().unwrap();
                assert_eq!(slot.received, []);
                assert_eq!(pairs(&slot.undecided), expected);
                assert!(slot.undecided.iter().all(|p| p.source == source));
            }
            assert_eq!(unit.unresolved.len(), 1);
            let error = unit.unresolved[0].to_string();
            assert!(error.contains("prefab skchr_spot_1"), "{error}");
            let error = load(data, &spot(0, 1, 1)).err().unwrap();
            let field = format!(
                "{SPOT}._modes[0]._attack[{}] from {SKILL} level 1",
                expected[0].0
            );
            assert!(error.contains(&field), "{error}");
        });
    }
}

#[test]
fn a_keyed_trait_reaches_the_slots_as_a_talent() {
    let mut cut = FIXTURE.clone();
    let mut candidate = cut[CHARS][SPOT]["talents"][0]["candidates"][0].clone();
    candidate["unlockCondition"] = json!({"phase": 0, "level": 1});
    candidate["blackboard"] =
        json!([{"key": "attack@x", "valueStr": "y"}, {"key": "z", "value": 1}]);
    let fields = candidate.as_object_mut().unwrap();
    fields.retain(|k, _| {
        [
            "unlockCondition",
            "requiredPotentialRank",
            "blackboard",
            "prefabKey",
            "rangeId",
        ]
        .contains(&k.as_str())
    });
    cut[CHARS][SPOT]["trait"] = json!({"candidates": [candidate]});
    with_data(&cut, |data| {
        let unit = assemble(data, &spot(0, 1, 0));
        for mode in &unit.modes {
            let expected = [("x", V::String("y".into()))];
            assert_eq!(received(&mode.attack), expected);
        }
        let error = load(data, &spot(0, 1, 0)).err().unwrap();
        let field = "char_284_spot._modes[0]._attack[x] from char_284_spot.trait.candidates[0]";
        assert!(error.contains(field), "{error}");
        // With the talent unlocked, two boards claim component "1".
        let unit = assemble(data, &spot(1, 1, 0));
        let error = unit.unresolved[0].to_string();
        assert!(error.contains("require one talent or trait"), "{error}");
    });
}

#[test]
fn an_unlocked_talent_assembles_but_does_not_load() {
    let m = spot(1, 1, 1);
    with_data(&FIXTURE, |data| {
        assert_eq!(assemble(data, &m).talents.len(), 1);
        let error = load(data, &m).err().unwrap();
        assert!(
            error.contains("squad[1].char_284_spot.talents[0].candidates[0]: unlocked"),
            "{error}"
        );
        assert!(assemble(data, &spot(0, 1, 1)).talents.is_empty());
        load(data, &spot(0, 1, 1)).unwrap();
    });
}

#[test]
fn skill_levels_change_parameters_but_not_the_shared_definitions() {
    let (low, high) = (spot(0, 1, 1), spot(0, 1, 7));
    let units = [&low, &high].map(|m| assemble(&MIRROR, m));
    let atk = units.each_ref().map(|unit| match &unit.parameters {
        Parameters::Member(p) => p
            .skill
            .as_ref()
            .unwrap()
            .board
            .blackboard
            .get("atk")
            .cloned(),
        Parameters::Enemy(_) => None,
    });
    assert_eq!(atk, [Some(V::Number(0.15)), Some(V::Number(0.45))]);
    let [a, b] = units
        .each_ref()
        .map(|u| u.modes[0].definition.attack.as_ref().unwrap());
    assert!(Arc::ptr_eq(a, b));
}

#[test]
fn enemy_talents_pass_both_prefixes_to_one_slot() {
    let unit = enemy("enemy_1256_lyacpa");
    let [mode] = &unit.modes[..] else {
        panic!("one mode");
    };
    let prefix = |a: &Option<Arc<arknights_sim::stage::Ability>>| {
        a.as_ref().unwrap().blackboard_prefix.clone()
    };
    assert_eq!(prefix(&mode.definition.combat), "");
    assert_eq!(prefix(&mode.definition.attack), "ranged.");
    // Table key: Passive.attack@ranged.atk_scale.
    assert_eq!(
        received(&mode.combat),
        [("ranged.atk_scale", V::Number(0.5))]
    );
    assert_eq!(received(&mode.attack), [("atk_scale", V::Number(0.5))]);
    assert_eq!(
        mode.attack.as_ref().unwrap().received[0].source,
        Source::EnemyTalent {
            enemy: "enemy_1256_lyacpa".into(),
            layers: vec![EnemyLayer::Database(0)]
        }
    );
}

#[test]
fn later_talents_replace_equal_keys_in_place() {
    // Two root talents, Aura then Bleeding.
    let key = "enemy_9026_acltm";
    let entries = json!([
        {"key": "Bleeding.attack@X", "valueStr": "late"},
        {"key": "Aura.attack@x", "value": 1}, {"key": "Aura.attack@only", "value": 2},
        {"key": "Aura.x", "value": 3},
    ]);
    let mut cut = CUT.clone();
    let data = json!({"prefabKey": {"m_defined": true, "m_value": key},
                      "talentBlackboard": entries, "skills": null});
    let row = json!({"key": key, "value": [{"level": 0, "enemyData": data}]});
    cut[DB]["enemies"].as_array_mut().unwrap().push(row);
    with_data(&cut, |data| {
        let unit = data.assemble(&PREFABS, UnitRef::Enemy { key, level: 0 });
        let unit = unit.unwrap();
        let mode = &unit.modes[0];
        for slot in [&mode.combat, &mode.attack]
            .into_iter()
            .filter(|s| s.is_some())
        {
            let expected = [("x", V::String("late".into())), ("only", V::Number(2.))];
            assert_eq!(received(slot), expected);
        }
        assert!(mode.combat.is_some() || mode.attack.is_some());
    });
}

#[test]
fn mode_indices_gate_talents_whose_table_keys_differ_in_case() {
    // Two root talents named Fire serve modes 0 and 1; the table writes fire.attack@….
    let unit = enemy("enemy_1515_bsnake");
    let slots: Vec<Vec<_>> = unit
        .modes
        .iter()
        .map(|m| {
            m.attack
                .iter()
                .chain(&m.combat)
                .map(|s| s.received.len())
                .collect()
        })
        .collect();
    assert_eq!(slots.len(), 4);
    assert!(slots[..2].iter().flatten().all(|&n| n == 4), "{slots:?}");
    assert!(slots[2..].iter().flatten().all(|&n| n == 0), "{slots:?}");
    assert!(!slots[0].is_empty() && !slots[1].is_empty(), "{slots:?}");

    // Mode 1 and the extra index 2.
    let unit = enemy("enemy_10144_xdelk");
    let data = unit.talents.iter().find(|t| t.definition.key == "data");
    assert_eq!(data.unwrap().definition.attack_modes, [1, 2]);

    // A talent below a mode serves only that mode, with or without an index of its own.
    let unit = enemy("enemy_19058_akdrgn");
    let ep = unit.talents.iter().find(|t| t.definition.key == "EpDamage");
    assert_eq!(ep.unwrap().definition.attack_modes, [0]);
    let unit = enemy("enemy_1528_manfri");
    let of = |key: &str| {
        let talent = unit.talents.iter().find(|t| t.definition.key == key);
        talent.unwrap().definition
    };
    assert_eq!(
        (of("Funnel_s2").mode, &*of("Funnel_s2").attack_modes),
        (Some(2), &[2][..])
    );
    assert_eq!(
        (of("Funnel_common").mode, &*of("Funnel_common").attack_modes),
        (None, &[0, 1, 2][..])
    );
}

#[test]
fn a_disabled_enemy_talent_is_off() {
    let unit = enemy("enemy_8018_etouch_1");
    let keys = |unit: &Assembly<'_>| -> Vec<String> {
        unit.talents
            .iter()
            .map(|t| t.definition.key.clone())
            .collect()
    };
    assert!(!keys(&unit).iter().any(|k| k == "PollutAbnormalImmune"));
    assert!(!keys(&unit).is_empty());
}

#[test]
fn an_enemy_uses_the_prefab_its_entry_names() {
    let unit = enemy("enemy_1177_dufrbl_2");
    let Parameters::Enemy(p) = &unit.parameters else {
        panic!("an enemy");
    };
    assert_eq!(p.prefab_key, "enemy_1177_dufrbl");
    assert_eq!(
        unit.modes.len(),
        PREFABS.modes(&p.prefab_key).unwrap().len()
    );
    let missing = UnitRef::Enemy {
        key: "enemy_missing",
        level: 0,
    };
    let error = MIRROR.assemble(&PREFABS, missing).unwrap_err();
    assert!(matches!(error, LoadError::Unsupported { .. }));
}
