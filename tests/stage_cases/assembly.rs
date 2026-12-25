use crate::common::export::save;
use crate::common::{
    CHARS, CUT, DB, ID, MIRROR, MODULE_LEVELS, MODULES, PREFABS, Root, SKILLS, SLIME, only,
};
use crate::unit_modes::{edited, exported, field, read, record};
use arknights_sim::stage::{
    Assembly, BlackboardValue as V, EnemyLayer, Failure, GameData, GridPosition, Input, Member,
    MemberParameters, Operation, Parameter, Parameters, PrefabData, Run, SkillType, SlotParameters,
    Source, UnitRef,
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
        module: None,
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
    enemy_of(&PREFABS, key)
}

fn enemy_of<'a>(prefabs: &'a PrefabData, key: &str) -> Assembly<'a> {
    let unit = UnitRef::Enemy { key, level: 0 };
    let unit = MIRROR.assemble(prefabs, unit).unwrap();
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

const ZOMSBR: &str = "enemy_1043_zomsbr_2";
const ZOMSBR_SPINE: &str = "CAB-af7831b62b401165c3d7571e706b4716_5324220112008395432";
const ZOMSBR_GAP: &str = "SkeletonAnimation [0,-7520472027467777466].skeletonDataAsset \
                          [4,5324220112008395432]: require this SkeletonDataAsset";

/// The real export, limited to some enemies, without the spine records `spines`.
fn without_spines(enemies: &[&str], spines: &[&str]) -> PrefabData {
    let root = exported(enemies, |_, _| None);
    let mut manifest = read(root.0.join("manifest.json").to_str().unwrap());
    let records = manifest["prefabs"].as_array_mut().unwrap();
    let before = records.len();
    records.retain(|e| e["kind"] != "spine" || !spines.contains(&e["key"].as_str().unwrap()));
    assert_eq!(before - records.len(), spines.len());
    save(&root, &manifest);
    PrefabData::open(&root.0).unwrap()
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
    pairs(&slot.as_ref().unwrap().received)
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
    assert!(unit.unresolved.is_empty(), "{:?}", unit.unresolved);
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
        assert_eq!(received(&mode.attack), []);
        assert!(mode.unsupported.is_none(), "{:?}", mode.unsupported);
    }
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
    assert_eq!(board.number("attack@max_target"), Some(6.));
    let [unit, skill] = &unit.unresolved[..] else {
        panic!("{:?}", unit.unresolved);
    };
    let (unit, skill) = (unit.to_string(), skill.to_string());
    assert!(unit.contains("char_172_svrash: require") && unit.contains("prefab"));
    assert!(
        skill.contains("skchr_svrash_3 level 10 prefab skchr_svrash_3: require this skill prefab"),
        "{skill}"
    );
}

/// The export with these fields of Spot's skill component.
fn skill_prefab(fields: &[(&str, Value)]) -> (Root, PrefabData) {
    let mut r = record("skill", SKILL);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let skill = objects
        .find(|o| o[1] == "Torappu.Battle.CastSkill")
        .unwrap();
    for (name, value) in fields {
        *field(skill, name) = value.clone();
    }
    edited(&[SLIME], "skill", SKILL, &r)
}

#[test]
fn the_skill_prefab_decides_which_modes_receive_its_attack_entries() {
    let entries = json!([
        {"key": "attack@Max_Target", "value": 6},
        // The prefix is case-sensitive, and stripped keys are stored in lower case.
        {"key": "Attack@other", "value": 1},
        {"key": "atk", "value": 0.15}, {"key": "base_attack_time", "value": 1.3},
        {"key": "duration", "value": 15},
    ]);
    let source = Source::Skill {
        id: SKILL.into(),
        level: 1,
    };
    let (index, extra) = (
        "_attackBlackboardModeIndex",
        "_extraAttackBlackboardModeIndices",
    );
    with_data(&skill_board(entries), |data| {
        for (fields, fed) in [
            (vec![], [false, true]),
            (vec![(index, json!(-1))], [true, true]),
            (vec![(index, json!(0))], [true, false]),
            (
                vec![(index, json!(0)), (extra, json!([5, 1]))],
                [true, true],
            ),
        ] {
            let (_root, prefabs) = skill_prefab(&fields);
            let unit = data.assemble(&prefabs, UnitRef::Member(&spot(0, 1, 1)));
            let unit = unit.unwrap();
            for (mode, fed) in unit.modes.iter().zip(fed) {
                let slot = &mode.attack.as_ref().unwrap().received;
                let all = [("max_target", V::Number(6.))];
                assert_eq!(pairs(slot), all[..usize::from(fed)], "{fields:?}");
                assert!(slot.iter().all(|p| p.source == source));
            }
        }
        // A slot that receives something is not executed, and the skill needs mode 1.
        let error = load(data, &spot(0, 1, 1)).err().unwrap();
        let mode = format!("{SPOT}._modes[1]._attack[max_target] from {SKILL} level 1");
        assert!(
            error.contains("ON_BUFF_START[0]._modeIndex mode 1:") && error.contains(&mode),
            "{error}"
        );
    });
}

#[test]
fn the_skill_prefab_decides_whether_the_duration_joins_the_attack_entries() {
    let duration = |key: &str, value: f64| json!([{"key": key, "value": value}]);
    let copy = |value| vec![("duration", V::Number(value))];
    let write = ("_writeDurationToAttackBlackboard", json!(1));
    let (_root, writes) = skill_prefab(&[write, ("_attackBlackboardModeIndex", json!(-1))]);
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
        (15., duration("attack@duration", 2.), copy(2.)),
    ] {
        let mut cut = skill_board(entries);
        cut[SKILLS][SKILL]["levels"][0]["duration"] = json!(level);
        with_data(&cut, |data| {
            let m = spot(0, 1, 1);
            let unit = data.assemble(&writes, UnitRef::Member(&m)).unwrap();
            for mode in &unit.modes {
                assert_eq!(received(&mode.attack), copied);
            }
        });
    }
    // The export does not write it.
    for mode in &assemble(&MIRROR, &spot(0, 1, 1)).modes {
        assert_eq!(received(&mode.attack), []);
    }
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
    let cut = without_spines(&[ZOMSBR], &[ZOMSBR_SPINE]);
    for (prefabs, key, reason) in [
        (
            &*PREFABS,
            "enemy_1031_mrogue",
            "_combat._damageType: require 1",
        ),
        (&cut, ZOMSBR, ZOMSBR_GAP),
    ] {
        let unit = enemy_of(prefabs, key);
        let error = unit.modes[0].unsupported.as_ref().unwrap().to_string();
        assert!(error.contains(key) && error.contains(reason), "{error}");
    }
    for key in [
        SLIME,
        "enemy_1003_ncbow_2",
        "enemy_1010_demon",
        "enemy_1011_wizard_2",
    ] {
        assert!(enemy(key).modes[0].unsupported.is_none(), "{key}");
    }
}

#[test]
fn a_skeleton_path_id_does_not_resolve_in_another_bundle() {
    const SKIN: &str = "char_120_hibisc_defaultskin";
    let root = exported(&[ZOMSBR], |kind, key| {
        let pointer = match (kind, key) {
            // File 4, not 5, contains this asset.
            ("enemy", ZOMSBR) => json!([5, 5324220112008395432_i64]),
            // A valid face of another skin is not local to this one.
            ("skin", SKIN) => json!([0, 1189542449334074591_i64]),
            _ => return None,
        };
        let mut unit = record(kind, key);
        let face = unit
            .as_array_mut()?
            .iter_mut()
            .find(|c| c[1] == "Spine.Unity.SkeletonAnimation")?;
        *field(face, "skeletonDataAsset") = pointer;
        Some(unit)
    });
    let data = PrefabData::open(&root.0).unwrap();
    let hibisc = Member {
        character: "char_120_hibisc".into(),
        ..spot(0, 1, 0)
    };
    let unit = MIRROR.assemble(&data, UnitRef::Member(&hibisc)).unwrap();
    for (unit, missing) in [
        (enemy_of(&data, ZOMSBR), "[5,5324220112008395432]"),
        (unit, "[0,1189542449334074591]"),
    ] {
        let [gap] = &unit.unresolved[..] else {
            panic!("expected only {missing}, got {:?}", unit.unresolved);
        };
        assert!(gap.to_string().contains(missing), "{gap}");
    }
}

#[test]
fn missing_animation_resources_are_named_where_they_are_referred_to() {
    const SHIELD: &str = "enemy_1006_shield";
    // Refers to the skeleton of SHIELD and has no bake record.
    const DQIELD: &str = "enemy_5034_dqield";
    const KATAR: &str = "enemy_1032_katar";
    let bake = "BakeMuzzleData: require this bake record";
    let katar = "SkeletonAnimation [0,-697433300932670858].skeletonDataAsset \
                 [4,-6436028352690039733]: require this SkeletonDataAsset";
    let shield = "SkeletonAnimation [0,-5165637122825260044].skeletonDataAsset \
                  [4,7129946451283936015]: require this SkeletonDataAsset";
    let dqield = "SkeletonAnimation [0,-8569138616746719119].skeletonDataAsset \
                  [7,7129946451283936015]: require this SkeletonDataAsset";
    let cut = without_spines(
        &[SLIME, ZOMSBR, SHIELD, DQIELD],
        &[
            ZOMSBR_SPINE,
            "CAB-4cdaf31e669f8d5caa552cc11103c0ac_7129946451283936015",
        ],
    );
    for (prefabs, key, expected) in [
        (&*PREFABS, SLIME, vec![]),
        (&PREFABS, ZOMSBR, vec![]),
        (&PREFABS, SHIELD, vec![]),
        (&PREFABS, DQIELD, vec![bake]),
        (&PREFABS, KATAR, vec![katar, bake]),
        (&cut, SLIME, vec![]),
        (&cut, ZOMSBR, vec![ZOMSBR_GAP]),
        (&cut, SHIELD, vec![shield]),
        (&cut, DQIELD, vec![dqield, bake]),
    ] {
        let gaps = enemy_of(prefabs, key).unresolved;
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
fn a_caller_can_build_what_it_reads() {
    let parameters = MemberParameters {
        skill: None,
        talents: Vec::new(),
        trait_candidate: None,
    };
    let unit = Assembly {
        parameters: Parameters::Member(Box::new(parameters)),
        skill: None,
        modes: Vec::new(),
        talents: Vec::new(),
        abilities: &[],
        unresolved: Vec::new(),
    };
    let read = with_data(&FIXTURE, |data| assemble(data, &spot(0, 1, 0)).parameters);
    assert_eq!(unit.parameters, read);
}

#[test]
fn an_unlocked_talent_assembles_but_does_not_load() {
    let m = spot(1, 1, 1);
    let mut cut = FIXTURE.clone();
    let candidates = &mut cut[CHARS][SPOT]["talents"][0]["candidates"];
    for candidate in candidates.as_array_mut().unwrap() {
        candidate["rangeId"] = json!("1-1");
    }
    with_data(&cut, |data| {
        assert_eq!(assemble(data, &m).talents.len(), 1);
        let error = load(data, &m).err().unwrap();
        assert!(
            error.contains("squad[1].char_284_spot.talents[0].candidates[0] rangeId: require"),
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
        Parameters::Member(p) => p.skill.as_ref().unwrap().board.blackboard.number("atk"),
        Parameters::Enemy(_) => None,
    });
    assert_eq!(atk, [Some(0.15), Some(0.45)]);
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
    let failure = only(MIRROR.assemble(&PREFABS, missing));
    assert!(matches!(failure, Failure::Refused { .. }));
}

#[test]
fn member_tables_are_read_once_at_open() {
    let root = Root::write(&FIXTURE);
    let data = GameData::open(&root.0).unwrap();
    for table in [CHARS, SKILLS, MODULES, MODULE_LEVELS] {
        std::fs::remove_file(root.0.join(table)).unwrap();
    }
    let m = spot(0, 1, 1);
    assemble(&data, &m);
    load(&data, &m).unwrap();
}
