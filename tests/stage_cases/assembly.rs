use crate::common::{CHARS, CUT, DB, ID, MIRROR, PREFABS, Root, SKILLS, SLIME};
use arknights_sim::stage::{
    Assembly, BlackboardValue as V, EnemyLayer, GameData, GridPosition, Input, LoadError, Member,
    Operation, Parameter, Parameters, Run, SkillType, SlotParameters, Source, UnitRef,
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, LazyLock};

const SPOT: &str = "char_284_spot";
const SILVERASH: &str = "char_172_svrash";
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
    let Parameters::Enemy(p) = &unit.parameters else {
        panic!("{key} is an enemy");
    };
    // Besides animation resources, only the components of its skills stay open.
    let skills = p.skills.iter().map(|s| &s.prefab_key);
    let names: Vec<_> = skills
        .map(|k| format!("{}.skills[{k}]: require", p.prefab_key))
        .collect();
    let gaps = unit.unresolved.iter().map(|e| e.to_string());
    let errors: Vec<_> = gaps
        .filter(|e| !e.contains("skeletonDataAsset [") && !e.contains("BakeMuzzleData"))
        .collect();
    assert_eq!(names.len(), errors.len(), "{errors:?}");
    assert!(
        names.iter().zip(&errors).all(|(n, e)| e.contains(n)),
        "{errors:?}"
    );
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

/// Spot's first skill level with other entries and no duration of its own.
fn skill_board(entries: Value) -> Value {
    let mut cut = FIXTURE.clone();
    cut[SKILLS][SKILL]["levels"][0]["duration"] = json!(-1);
    cut[SKILLS][SKILL]["levels"][0]["blackboard"] = entries;
    cut
}

#[test]
fn spot_assembles_into_the_diagram_of_the_requirements() {
    let mut m = spot(1, 55, 7);
    m.potential = 4;
    let unit = assemble(&MIRROR, &m);
    let [gap] = &unit.unresolved[..] else {
        panic!("{:?}", unit.unresolved);
    };
    assert!(gap.to_string().contains("skill prefab"), "{gap}");
    assert!(unit.abilities.is_empty() && unit.modes.iter().all(|m| m.general.is_empty()));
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
    assert_eq!(skill.skill_type, SkillType::Manual);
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
        let slot = mode.attack.as_ref().unwrap();
        assert_eq!(slot.received, []);
        assert_eq!(pairs(&slot.undecided), [("duration", V::Number(25.))]);
    }
    assert!(
        unit.modes[0].unsupported.is_none(),
        "{:?}",
        unit.modes[0].unsupported
    );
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
        skill.contains(
            "skchr_svrash_3 level 10 type Manual prefab skchr_svrash_3: require the skill prefab"
        ),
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
fn a_duration_the_skill_may_copy_is_undecided_but_does_not_stop_a_run() {
    let duration = |key: &str, value: f64| json!([{"key": key, "value": value}]);
    let copy = |value| vec![("duration", V::Number(value))];
    for (level, entries, copied) in [
        (15., json!([]), copy(15.)),
        // The level's duration replaces the entry; a negative one keeps it.
        (15., duration("Duration", 4.), copy(15.)),
        (-1., duration("duration", 4.), copy(4.)),
        (-1., json!([]), vec![]),
        (0., json!([]), vec![]),
        // Positive as f32, zero as FP.
        (1e-10, json!([]), vec![]),
        // ContainsKey ignores case, the projection of attack entries does not.
        (15., duration("Attack@Duration", 2.), vec![]),
    ] {
        let mut cut = skill_board(entries);
        cut[SKILLS][SKILL]["levels"][0]["duration"] = json!(level);
        with_data(&cut, |data| {
            let unit = assemble(data, &spot(0, 1, 1));
            let source = Source::SkillDuration {
                id: SKILL.into(),
                level: 1,
            };
            for mode in &unit.modes {
                let slot = mode.attack.as_ref().unwrap();
                assert_eq!(slot.received, []);
                assert_eq!(pairs(&slot.undecided), copied);
                assert!(slot.undecided.iter().all(|p| p.source == source));
            }
            // The skill's component is missing whatever its board holds.
            let [e] = &unit.unresolved[..] else {
                panic!("{:?}", unit.unresolved);
            };
            let error = e.to_string();
            let field = format!("{SPOT}.{SKILL} level 1 type Manual prefab {SKILL}: require");
            assert!(error.contains(&field), "{error}");
            load(data, &spot(0, 1, 1)).unwrap();
        });
    }
}

#[test]
fn a_duration_beside_attack_entries_stays_undecided_and_is_rejected_with_them() {
    let mut cut = skill_board(json!([{"key": "attack@x", "value": 1}]));
    cut[SKILLS][SKILL]["levels"][0]["duration"] = json!(15);
    with_data(&cut, |data| {
        let unit = assemble(data, &spot(0, 1, 1));
        let slot = unit.modes[0].attack.as_ref().unwrap();
        let expected = [("x", V::Number(1.)), ("duration", V::Number(15.))];
        assert_eq!(pairs(&slot.undecided), expected);
        let error = load(data, &spot(0, 1, 1)).err().unwrap();
        assert!(error.contains("_attack[x] from"), "{error}");
    });
}

/// The reason a run accepts a copied duration: no component of a playable character or projectile
/// names the key except the attack's `_cooldownKey`, which `_timeMode` 0 leaves unread.
#[test]
fn only_the_unread_cooldown_key_names_duration() {
    let read =
        |path: &Path| serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap();
    let schema = read(Path::new("prefab_data/schema.json"));
    let mut found = 0;
    for kind in ["character", "projectile"] {
        for file in std::fs::read_dir(Path::new("prefab_data").join(kind)).unwrap() {
            for object in read(&file.unwrap().path()).as_array().unwrap() {
                if !object[2].to_string().to_lowercase().contains("duration") {
                    continue;
                }
                let mut types = schema.as_array().unwrap().iter();
                let tree = &types.find(|t| t["type"] == object[1]).unwrap()["tree"][3];
                let fields = tree
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| f[1].as_str().unwrap());
                for (name, value) in fields.zip(object[2].as_array().unwrap()) {
                    if value.to_string().to_lowercase().contains("duration") {
                        assert_eq!((name, value), ("_cooldownKey", &json!("duration")));
                        found += 1;
                    }
                }
            }
        }
    }
    assert!(found > 0);
}

#[test]
fn abilities_outside_the_slots_are_listed_and_keep_the_mode_unsupported() {
    // A general ability in its mode, which receives the mode's board.
    let unit = enemy("enemy_1515_bsnake");
    let mode = unit.modes.iter().find(|m| !m.general.is_empty()).unwrap();
    assert_eq!(mode.general.len(), mode.definition.general.len());
    assert!(unit.modes.iter().all(|m| m.unsupported.is_some()));

    // Common abilities of the unit.
    let unit = enemy("enemy_10193_ubhh");
    let fields: Vec<_> = unit.abilities.iter().map(|a| &*a.field).collect();
    assert!(fields.contains(&"_commonAbilities[0]"), "{fields:?}");
    let first = &unit.abilities[0];
    let expected = format!(
        "{} {} [0,{}]",
        first.field, first.ability.class, first.ability.path_id
    );
    for mode in &unit.modes {
        let error = mode.unsupported.as_ref().unwrap().to_string();
        assert!(error.contains(&expected), "{error}");
    }

    // A null entry is no ability: this enemy stays admitted, and only lacks its resources.
    let unit = enemy("enemy_1032_katar");
    assert!(unit.modes[0].general.is_empty() && unit.abilities.is_empty());
    let error = unit.modes[0].unsupported.as_ref().unwrap().to_string();
    assert!(
        error.contains("BakeMuzzleData: require this bake record"),
        "{error}"
    );
}

#[test]
fn a_mode_a_squad_run_cannot_execute_says_why() {
    for (key, reason) in [
        (
            "enemy_1010_demon",
            "SkeletonAnimation [0,7290594940227027724].skeletonDataAsset [3,-2186287270104982945]: require",
        ),
        ("enemy_1031_mrogue", "_combat._damageType: require 1"),
        (
            "enemy_1043_zomsbr_2",
            "SkeletonAnimation [0,-7520472027467777466].skeletonDataAsset [4,5324220112008395432]: require",
        ),
    ] {
        let unit = enemy(key);
        let error = unit.modes[0].unsupported.as_ref().unwrap().to_string();
        assert!(error.contains(key) && error.contains(reason), "{error}");
    }
    for key in [SLIME, "enemy_1003_ncbow_2"] {
        assert!(enemy(key).modes[0].unsupported.is_none(), "{key}");
    }
}

#[test]
fn missing_animation_resources_are_named_where_they_are_referred_to() {
    let skeleton = "SkeletonAnimation [0,-7520472027467777466].skeletonDataAsset \
                    [4,5324220112008395432]: require this SkeletonDataAsset";
    let bake = "BakeMuzzleData: require this bake record";
    for (key, expected) in [
        (SLIME, vec![]),
        ("enemy_1043_zomsbr_2", vec![skeleton]),
        // Refers to the skeleton of enemy_1006_shield, which has a record.
        ("enemy_5034_dqield", vec![bake]),
        ("enemy_1032_katar", vec!["skeletonDataAsset [", bake]),
    ] {
        let gaps = enemy(key).unresolved;
        assert_eq!(gaps.len(), expected.len(), "{gaps:?}");
        for (gap, expected) in gaps.iter().zip(expected) {
            let gap = gap.to_string();
            assert!(gap.contains(key) && gap.contains(expected), "{gap}");
        }
    }
}

#[test]
fn an_enemy_talent_entry_without_a_receiver_is_unresolved() {
    let unit = |key, level| MIRROR.assemble(&PREFABS, UnitRef::Enemy { key, level });
    let gaps = |key, level| -> Vec<String> {
        let gaps = unit(key, level).unwrap().unresolved;
        let gaps = gaps.iter().map(|e| e.to_string());
        gaps.filter(|e| e.contains("talentBlackboard")).collect()
    };
    let [gap] = &gaps("enemy_15035_dqbone", 0)[..] else {
        panic!("one entry has no talent key");
    };
    let expected = "talentBlackboard [Database(0)] key rarity: require a talent component";
    assert!(gap.contains(expected), "{gap}");
    // A key without a component of that name.
    let gap = gaps("enemy_1042_frostd", 0).join("\n");
    assert!(gap.contains("key defup.range_radius: require"), "{gap}");
    // Matching ignores case, and a disabled component still is the receiver.
    for key in ["enemy_1515_bsnake", "enemy_8018_etouch_1"] {
        assert_eq!(gaps(key, 0), [""; 0]);
    }
}

#[test]
fn a_run_accepts_a_missing_skill_prefab_only_for_a_manual_skill() {
    for (ty, name) in [(0, "Passive"), (1, "Manual"), (2, "Auto")] {
        let mut cut = FIXTURE.clone();
        cut[SKILLS][SKILL]["levels"][0]["skillType"] = json!(ty);
        with_data(&cut, |data| {
            let expected = format!("{SKILL} level 1 type {name} prefab {SKILL}: require the skill");
            match load(data, &spot(0, 1, 1)) {
                Ok(_) => assert_eq!(name, "Manual"),
                Err(e) => assert!(name != "Manual" && e.contains(&expected), "{e}"),
            }
            let gap = assemble(data, &spot(0, 1, 1)).unresolved.remove(0);
            assert!(gap.to_string().contains(&expected), "{gap}");
        });
    }
    let mut cut = FIXTURE.clone();
    cut[SKILLS][SKILL]["levels"][0]["skillType"] = json!(3);
    let error = with_data(&cut, |data| load(data, &spot(0, 1, 1)).err().unwrap());
    let expected = format!("{SKILL}.levels[0].skillType: expected PASSIVE (0)");
    assert!(error.contains(&expected), "{error}");
}

#[test]
fn enemy_skills_name_their_unresolved_components() {
    let unit = enemy("enemy_1223_dmech");
    let error = unit.unresolved[0].to_string();
    assert!(
        error.contains("skills[charge_gunctrl]: require its EnemySkill"),
        "{error}"
    );
}

#[test]
fn a_selected_talent_without_a_component_is_unresolved() {
    let mut cut = FIXTURE.clone();
    for c in cut[CHARS][SPOT]["talents"][0]["candidates"]
        .as_array_mut()
        .unwrap()
    {
        c["prefabKey"] = json!("9");
    }
    with_data(&cut, |data| {
        let unit = assemble(data, &spot(1, 1, 0));
        assert!(unit.talents.is_empty());
        let error = unit.unresolved[0].to_string();
        assert!(
            error.contains("talents[0].candidates[0] prefabKey 9: require"),
            "{error}"
        );
    });
}

#[test]
fn boards_equal_the_native_capture() {
    // main_10-06, events 798851 to 798862 and 757285 of run 41-p51-b.
    let unit = enemy("enemy_1229_darmy");
    let ratio = V::Number(0.37);
    let mut talents = unit.talents.iter();
    let talent = talents.find(|t| t.definition.key.eq_ignore_ascii_case("epdamage"));
    assert_eq!(
        pairs(&talent.unwrap().received),
        [("attack@ep_damage_ratio", ratio.clone())]
    );
    assert_eq!(
        received(&unit.modes[0].combat),
        [("ep_damage_ratio", ratio)]
    );

    let unit = enemy("enemy_1223_dmech");
    let mut talents = unit.talents.iter();
    let talent = talents.find(|t| t.definition.key.eq_ignore_ascii_case("deathrattle"));
    let summoned = V::String("enemy_1220_dzoms".into());
    let mut board = pairs(&talent.unwrap().received);
    // Native assigns numbers first, then strings; the order has no effect.
    board.sort_by_key(|(key, _)| key.to_string());
    assert_eq!(board, [("delay", V::Number(1.)), ("enemy_key", summoned)]);
    assert_eq!(received(&unit.modes[0].combat), []);
}

#[test]
fn every_enemy_entry_assembles_except_four_with_unusable_keys() {
    let database: Value =
        serde_json::from_slice(&std::fs::read(Path::new("data").join(DB)).unwrap()).unwrap();
    let mut errors = Vec::new();
    for entry in database["enemies"].as_array().unwrap() {
        let key = entry["key"].as_str().unwrap();
        for row in entry["value"].as_array().unwrap() {
            let level = row["level"].as_i64().unwrap() as i32;
            match MIRROR.assemble(&PREFABS, UnitRef::Enemy { key, level }) {
                Ok(_) => {}
                Err(e) => errors.push(e.to_string().split_once(": ").unwrap().1.to_owned()),
            }
        }
    }
    let null = "value[0].enemyData.skills[0].blackboard[0].key: expected string";
    let line_feed = "key: require a nonempty printable ASCII key";
    assert_eq!(
        errors,
        [
            format!("enemy_10101_crgun.{null}"),
            format!("enemy_10101_crgun_2.{null}"),
            format!("enemy_2123_dyjsww.value[0].enemyData.talentBlackboard[6].{line_feed}"),
            format!("enemy_2130_dyswrd.value[0].enemyData.talentBlackboard[0].{line_feed}"),
        ]
    );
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
    let mut data = cut[DB]["enemies"][0]["value"][0]["enemyData"].clone();
    data["prefabKey"] = json!({"m_defined": true, "m_value": key});
    data["talentBlackboard"] = entries;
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

#[test]
fn member_tables_are_read_once_at_open() {
    let root = Root::write(&FIXTURE);
    let data = GameData::open(&root.0).unwrap();
    for table in [CHARS, SKILLS] {
        std::fs::remove_file(root.0.join(table)).unwrap();
    }
    let m = spot(0, 1, 1);
    assemble(&data, &m);
    load(&data, &m).unwrap();
}
