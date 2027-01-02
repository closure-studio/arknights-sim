use crate::common::{CHARS, CUT, DB, ID, LEVEL, MIRROR, PREFABS, Root, SKILLS, SLIME};
use arknights_sim::stage::{
    Blackboard, BlackboardValue as V, EnemyLayer, EnemyParameters, GameData, GridPosition, Input,
    Member, MemberParameters, Operation, Parameters, Run, Source, UnitRef,
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::LazyLock;

const SILVERASH: &str = "char_172_svrash";
const SPOT: &str = "char_284_spot";

static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(Path::new("data/gamedata").join(file)).unwrap())
            .unwrap()
    };
    let mut cut = CUT.clone();
    let (characters, skills) = (read(CHARS), read(SKILLS));
    for id in [SILVERASH, SPOT] {
        cut[CHARS][id] = characters[id].clone();
        for slot in characters[id]["skills"].as_array().unwrap() {
            let id = slot["skillId"].as_str().unwrap();
            cut[SKILLS][id] = skills[id].clone();
        }
    }
    let ranges = "excel/range_table.json";
    cut[ranges] = read(ranges);
    cut
});

fn member(character: &str, phase: usize, level: i32, skill: i32, skill_level: i32) -> Member {
    Member {
        card: 1,
        character: character.into(),
        phase,
        level,
        favor: 0,
        potential: 0,
        skill,
        skill_level,
        skin: None,
        module: None,
    }
}

fn silverash(skill: i32) -> Member {
    member(SILVERASH, 2, 90, skill, 10)
}

fn parameters(data: &GameData, m: &Member) -> Result<MemberParameters, String> {
    let unit = data.assemble(&PREFABS, UnitRef::Member(m));
    match unit.map_err(|e| e.to_string())?.parameters {
        Parameters::Member(p) => Ok(*p),
        other => panic!("{other:?}"),
    }
}

fn read(cut: &Value, m: &Member) -> Result<MemberParameters, String> {
    let root = Root::write(cut);
    parameters(&GameData::open(&root.0).unwrap(), m)
}

fn enemy_parameters(data: &GameData, unit: UnitRef<'_>) -> Result<EnemyParameters, String> {
    let unit = data.assemble(&PREFABS, unit);
    match unit.map_err(|e| e.to_string())?.parameters {
        Parameters::Enemy(p) => Ok(p),
        other => panic!("{other:?}"),
    }
}

fn enemy(value: Value) -> Result<EnemyParameters, String> {
    let level = value.as_array().unwrap().last().unwrap()["level"]
        .as_i64()
        .unwrap();
    let mut cut = CUT.clone();
    cut[DB]["enemies"][0]["value"] = value;
    let root = Root::write(&cut);
    let level = level as i32;
    enemy_parameters(
        &GameData::open(&root.0).unwrap(),
        UnitRef::Enemy { key: SLIME, level },
    )
}

fn board(entries: &[(&str, V)]) -> Vec<(String, V)> {
    entries
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn load(m: Member) -> Result<Run, String> {
    let root = Root::write(&FIXTURE);
    let input = Input {
        squad: vec![m],
        operations: vec![Operation {
            stamp: 1f32.to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row: 3, col: 5 },
            direction: 0,
        }],
    };
    Run::load(&GameData::open(&root.0).unwrap(), ID, &PREFABS, &input).map_err(|e| e.to_string())
}

#[test]
fn silverash_reports_parameters_and_loads() {
    let p = parameters(&MIRROR, &silverash(2)).unwrap();
    let skill = p.skill.unwrap();
    assert_eq!(skill.duration, 30.);
    assert_eq!(skill.range_id.as_deref(), Some("3-7"));
    assert_eq!(
        skill.board.source,
        Source::Skill {
            id: "skchr_svrash_3".into(),
            level: 10
        }
    );
    let all = &skill.board.blackboard;
    assert_eq!(
        all.entries(),
        board(&[
            ("def", V::Number(-0.7)),
            ("atk", V::Number(2.)),
            ("attack@max_target", V::Number(6.)),
            ("duration", V::Number(30.)),
        ])
    );
    assert_eq!(all.number("max_target"), None);
    // The second talent has an empty board, which is not a missing talent.
    assert_eq!(p.talents.len(), 2);
    assert_eq!(p.talents[1].board.blackboard, Blackboard::default());
    let bonus = p.trait_candidate.unwrap().board;
    assert_eq!(bonus.blackboard.number("atk_scale"), Some(0.8));
    assert_eq!(
        bonus.source,
        Source::Trait {
            character: SILVERASH.into(),
            candidate: 0
        }
    );
    load(silverash(2)).unwrap();
}

#[test]
fn skill_levels_count_from_one_and_keep_a_null_range() {
    for (level, atk) in [(1, 0.15), (7, 0.45)] {
        let skill = read(&FIXTURE, &member(SPOT, 0, 1, 0, level))
            .unwrap()
            .skill
            .unwrap();
        assert_eq!(skill.board.blackboard.number("atk"), Some(atk));
    }
    let skill = |i| read(&FIXTURE, &silverash(i)).unwrap().skill.unwrap();
    assert_eq!(skill(0).range_id, None);
    assert_eq!(skill(1).range_id.as_deref(), Some("1-2"));
}

#[test]
fn a_skill_duration_replaces_its_entry_unless_negative() {
    for (duration, expected) in [(-1., 4.), (-2e-5, 4.), (-1e-5, -1e-5), (0., 0.), (9., 9.)] {
        let mut cut = FIXTURE.clone();
        let level = &mut cut[SKILLS]["skchr_spot_1"]["levels"][0];
        level["duration"] = json!(duration);
        level["blackboard"] = json!([{"key": "duration", "value": 4}]);
        let skill = read(&cut, &member(SPOT, 0, 1, 0, 1)).unwrap().skill;
        let board = skill.unwrap().board.blackboard;
        assert_eq!(board.entries(), [("duration".into(), V::Number(expected))]);
    }
}

#[test]
fn equal_keys_of_different_sources_stay_apart() {
    let p = parameters(&MIRROR, &member(SPOT, 1, 55, 0, 7)).unwrap();
    assert_eq!(p.skill.unwrap().duration, 25.);
    assert_eq!(p.talents[0].board.blackboard.number("duration"), Some(3.));

    let def = |skill| {
        read(&FIXTURE, &silverash(skill))
            .unwrap()
            .skill
            .unwrap()
            .board
            .blackboard
            .number("def")
    };
    assert_eq!(def(1), Some(1.));
    assert_eq!(def(2), Some(-0.7));
}

#[test]
fn the_highest_unlocked_candidate_is_selected_whatever_the_table_order() {
    let mut reversed = FIXTURE.clone();
    reversed[CHARS][SPOT]["talents"][0]["candidates"]
        .as_array_mut()
        .unwrap()
        .reverse();
    for (level, potential, candidate, prob) in [
        (1, 0, 0, 0.1),
        (1, 4, 1, 0.15),
        (54, 4, 1, 0.15),
        (55, 0, 2, 0.2),
        (55, 4, 3, 0.25),
    ] {
        let mut m = member(SPOT, 1, level, -1, 0);
        m.potential = potential;
        for (cut, index) in [(&*FIXTURE, candidate), (&reversed, 3 - candidate)] {
            let p = read(cut, &m).unwrap();
            assert_eq!(p.skill, None);
            assert_eq!(p.talents.len(), 1);
            let board = &p.talents[0].board;
            assert_eq!(board.blackboard.number("prob"), Some(prob));
            assert_eq!(
                board.source,
                Source::Talent {
                    character: SPOT.into(),
                    talent: 0,
                    candidate: index
                }
            );
        }
    }
    let mut m = member(SPOT, 0, 40, -1, 0);
    m.potential = 5;
    assert_eq!(read(&FIXTURE, &m).unwrap().talents, []);

    let mut tied = FIXTURE.clone();
    let list = &mut tied[CHARS][SPOT]["talents"][0]["candidates"];
    list[1] = list[0].clone();
    let error = read(&tied, &member(SPOT, 1, 1, -1, 0)).unwrap_err();
    assert!(
        error.contains("talents[0].candidates[1]: require distinct"),
        "{error}"
    );
}

/// 4428C48–CF8: in this four-row bundle the two empty `#` candidates sort behind their peers.
#[test]
fn a_tied_module_talent_uses_the_first_unlocked_candidate() {
    let module = "uniequip_004_pasngr";
    for (level, phase) in [(2, 1), (3, 2)] {
        for (potential, candidate, scale) in [(0, 0, 1.20), (4, 0, 1.20), (5, 1, 1.25)] {
            let mut m = member("char_472_pasngr", 2, 60, 0, 7);
            m.potential = potential;
            m.module = Some(arknights_sim::stage::Module {
                id: module.into(),
                level,
            });
            let p = parameters(&MIRROR, &m).unwrap();
            let talent = p
                .talents
                .iter()
                .find(|t| t.prefab_key.as_deref() == Some("1"))
                .unwrap();
            assert_eq!(
                talent.board.source,
                Source::Module {
                    module: module.into(),
                    phase,
                    part: 2,
                    of_trait: false,
                    candidate,
                }
            );
            let key = "pasngr_t_1[enhance].damage_scale";
            assert_eq!(talent.board.blackboard.number(key), Some(scale));
        }
    }
}

#[test]
fn missing_zero_and_string_values_are_distinct() {
    let mut cut = FIXTURE.clone();
    cut[SKILLS]["skchr_spot_1"]["levels"][0]["blackboard"] = json!([
        {"key": "zero", "value": 0}, {"key": "empty", "value": 2, "valueStr": ""},
        {"key": "Attack@A", "value": 1}, {"key": "attack@Name", "valueStr": "x"},
    ]);
    let m = member(SPOT, 0, 1, 0, 1);
    let b = read(&cut, &m).unwrap().skill.unwrap().board.blackboard;
    assert_eq!(b.number("missing"), None);
    assert_eq!(b.number("ZERO"), Some(0.));
    assert_eq!(b.number("empty"), Some(2.));
    cut[SKILLS]["skchr_spot_1"]["levels"][0]["blackboard"] = json!([{"key": null, "value": 1}]);
    let b = read(&cut, &m).unwrap().skill.unwrap().board.blackboard;
    assert_eq!(b.entries(), [("duration".into(), V::Number(15.))]);
    cut[SKILLS]["skchr_spot_1"]["levels"][0]["blackboard"] =
        json!([{"key":"a"},{"key":"a\n","value":1},{"key":"b","valueStr":""}]);
    let b = read(&cut, &m).unwrap().skill.unwrap().board.blackboard;
    assert_eq!(
        (b.number("a"), b.number("a\n"), b.number("b")),
        (Some(0.), Some(1.), Some(0.))
    );
    cut[SKILLS]["skchr_spot_1"]["levels"][0]["blackboard"] = json!([{"key":"","value":1}]);
    let error = read(&cut, &m).unwrap_err();
    assert!(
        error.contains(SKILLS) && error.contains("blackboard[0].key: require"),
        "{error}"
    );
}

#[test]
fn a_lookup_in_one_table_row_takes_the_first_entry_of_its_name_and_type() {
    let mut cut = FIXTURE.clone();
    // Native neither refuses a row like this nor merges it (4351BA0, 4350038).
    cut[SKILLS]["skchr_spot_1"]["levels"][0]["blackboard"] = json!([
        {"key": "ATK", "value": 9, "valueStr": "x"},
        {"key": "atk", "value": 1}, {"key": "ATK", "value": 2},
    ]);
    let p = read(&cut, &member(SPOT, 1, 1, 0, 1)).unwrap();
    let board = p.skill.unwrap().board.blackboard;
    assert_eq!(
        (board.number("atk"), board.text("atk")),
        (Some(1.), Some("x"))
    );
    // The duration of the skill comes behind them.
    let keys: Vec<_> = board.entries().iter().map(|(key, _)| &**key).collect();
    assert_eq!(keys, ["ATK", "atk", "ATK", "duration"]);
}

#[test]
fn member_errors_name_the_field() {
    for (m, field) in [
        (member(SPOT, 0, 1, 0, 0), "skill_level"),
        (member(SPOT, 0, 1, 0, 8), "skill_level"),
        (member(SPOT, 0, 1, 0, -1), "skill_level"),
        (member(SPOT, 0, 1, -1, 1), "skill_level"),
        (member(SPOT, 0, 1, 1, 1), "skill"),
        (member(SPOT, 0, 41, -1, 0), "level"),
        (member(SPOT, 2, 1, -1, 0), "phase"),
    ] {
        let expected = format!("squad[1].{field}: require");
        for error in [
            read(&FIXTURE, &m).unwrap_err(),
            load(m.clone()).err().unwrap(),
        ] {
            assert!(error.contains(&expected), "{error}");
        }
    }
    let error = read(&FIXTURE, &member("other", 0, 1, -1, 0)).unwrap_err();
    assert!(error.contains("squad[1].character: require"), "{error}");
    let mut m = member(SPOT, 0, 1, -1, 0);
    m.potential = 6;
    let error = read(&FIXTURE, &m).unwrap_err();
    assert!(error.contains("squad[1].potential: require"), "{error}");
}

#[test]
fn a_missing_table_member_is_a_located_error() {
    for (table, object, name, path) in [
        (CHARS, "", "maxPotentialLevel", ".maxPotentialLevel"),
        (CHARS, "", "phases", ".phases"),
        (CHARS, "/phases/1", "maxLevel", ".phases[1].maxLevel"),
        (CHARS, "", "skills", ".skills"),
        (CHARS, "/skills/0", "skillId", ".skills[0].skillId"),
        (
            CHARS,
            "/skills/0",
            "overridePrefabKey",
            ".skills[0].overridePrefabKey",
        ),
        (CHARS, "", "talents", ".talents"),
        (CHARS, "/talents/0", "candidates", ".talents[0].candidates"),
        (CHARS, "", "trait", ".trait"),
        (CHARS, "", "profession", ".profession"),
        (CHARS, "", "subProfessionId", ".subProfessionId"),
        (CHARS, "", "favorKeyFrames", ".favorKeyFrames"),
        (
            CHARS,
            "/favorKeyFrames/1/data",
            "def",
            ".favorKeyFrames[1].data.def",
        ),
        (CHARS, "/phases/1", "rangeId", ".phases[1].rangeId"),
        (
            CHARS,
            "/phases/1/attributesKeyFrames/0/data",
            "atk",
            ".phases[1].attributesKeyFrames[0].data.atk",
        ),
        (SKILLS, "", "levels", ".levels"),
        (SKILLS, "/levels/0", "prefabId", ".levels[0].prefabId"),
    ] {
        let id = if table == CHARS { SPOT } else { "skchr_spot_1" };
        let mut cut = FIXTURE.clone();
        let object = cut[table][id].pointer_mut(object).unwrap();
        object.as_object_mut().unwrap().remove(name).unwrap();
        let error = read(&cut, &member(SPOT, 1, 1, 0, 1)).unwrap_err();
        assert!(error.contains(&format!("{table}: {id}{path}: ")), "{error}");
    }
    let mut cut = FIXTURE.clone();
    cut[CHARS][SPOT]["skills"][0]["overridePrefabKey"] = json!(5);
    let error = read(&cut, &member(SPOT, 1, 1, 0, 1)).unwrap_err();
    assert!(
        error.contains("skills[0].overridePrefabKey: expected string"),
        "{error}"
    );
}

#[test]
fn enemy_layers_append_changed_keys_and_merge_skill_boards() {
    let skill = |key: &str, priority: i32, board: Value| {
        json!({"prefabKey": key, "priority": priority, "cooldown": 2.5, "initCooldown": 1,
               "spCost": 3, "blackboard": board})
    };
    let layer = |level: i32, talent: Value, skills: Value| {
        let mut data = CUT[DB]["enemies"][0]["value"][0]["enemyData"].clone();
        if level > 0 {
            data["prefabKey"] = json!({"m_defined": false, "m_value": null});
        }
        data["talentBlackboard"] = talent;
        data["skills"] = skills;
        json!({"level": level, "enemyData": data})
    };
    let p = enemy(json!([
        layer(
            0,
            json!([{"key": "T.a", "value": 1}, {"key": "T.b", "value": 2}, {"key": "T.a", "value": 3}]),
            json!([
                skill("S", 1, json!([{"key": "x", "value": 1}, {"key": "y", "value": 1}])),
                skill("Null", 2, Value::Null),
                skill("S", 4, json!([{"key": "x", "valueStr": "twice"}])),
                skill("Cleared", 5, json!([{"key": "x", "value": 1}])),
            ])
        ),
        layer(1, json!([]), Value::Null),
        layer(
            2,
            json!([{"key": "T.b", "value": 0}]),
            json!([skill("S", 6, json!([{"key": "y", "value": 0}])), skill("Cleared", 7, json!([]))])
        ),
    ]))
    .unwrap();
    assert_eq!(p.prefab_key, SLIME);
    let talent = p.talent;
    assert_eq!(
        talent.source,
        Source::EnemyTalent {
            enemy: SLIME.into(),
            layers: vec![EnemyLayer::Database(0), EnemyLayer::Database(2)]
        }
    );
    assert_eq!(
        talent.blackboard.entries(),
        board(&[("T.a", V::Number(3.)), ("T.b", V::Number(0.))])
    );
    let keys: Vec<_> = p
        .skills
        .iter()
        .map(|s| (&*s.prefab_key, s.priority, s.layer))
        .collect();
    assert_eq!(
        keys,
        [
            ("Null", 2, EnemyLayer::Database(0)),
            ("S", 6, EnemyLayer::Database(2)),
            ("Cleared", 7, EnemyLayer::Database(2)),
        ]
    );
    assert_eq!(p.skills[0].board, None);
    let s = &p.skills[1];
    assert_eq!((s.cooldown, s.init_cooldown, s.sp_cost), (2.5, 1., 3));
    assert_eq!(
        s.board.as_ref().unwrap().blackboard.entries(),
        board(&[("x", V::String("twice".into())), ("y", V::Number(0.))])
    );
    let cleared = p.skills[2].board.as_ref().unwrap();
    assert_eq!(cleared.blackboard, Blackboard::default());

    let skills = json!([skill("S", 0, Value::Null), skill("s", 0, Value::Null)]);
    // They are apart here and go to one component, whose later one counts.
    let p = enemy(json!([layer(0, Value::Null, skills)])).unwrap();
    let keys: Vec<_> = p.skills.iter().map(|s| &*s.prefab_key).collect();
    assert_eq!(keys, ["S", "s"]);
}

#[test]
fn enemy_levels_apply_up_to_an_existing_level() {
    for (level, cooldown, max) in [(-1, 30., 2.), (0, 30., 2.), (1, 21., 3.)] {
        let key = "enemy_1505_frstar";
        let p = enemy_parameters(&MIRROR, UnitRef::Enemy { key, level }).unwrap();
        let shield = p
            .skills
            .iter()
            .find(|s| s.prefab_key == "IceShield")
            .unwrap();
        assert_eq!((shield.priority, shield.cooldown), (2, cooldown));
        let count = shield.board.as_ref().unwrap().blackboard.number("max_cnt");
        assert_eq!(count, Some(max));
    }
    for (key, level) in [("enemy_1505_frstar", 9), ("other", 0)] {
        let error = enemy_parameters(&MIRROR, UnitRef::Enemy { key, level }).unwrap_err();
        assert!(error.contains(DB) && error.contains("require"), "{error}");
    }
}

#[test]
fn stage_overrides_are_their_own_layer() {
    let mut cut = CUT.clone();
    let row = cut[DB]["enemies"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r["key"] == SLIME)
        .unwrap();
    row["value"][0]["enemyData"]["talentBlackboard"] = json!([{"key": "T.a", "value": 1}]);
    let mut data = row["value"][0]["enemyData"].clone();
    data["talentBlackboard"] = json!([{"key": "T.b", "value": 2}]);
    let refs = cut[LEVEL]["enemyDbRefs"].as_array_mut().unwrap();
    let slime = refs.iter_mut().find(|r| r["id"] == SLIME).unwrap();
    slime["overwrittenData"] = data;
    let layers = |cut: &Value| {
        let root = Root::write(cut);
        root.load(&PREFABS).unwrap();
        let unit = UnitRef::StageEnemy {
            stage_id: ID,
            key: SLIME,
        };
        let p = enemy_parameters(&GameData::open(&root.0).unwrap(), unit).unwrap();
        match p.talent.source {
            Source::EnemyTalent { layers, .. } => layers,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(layers(&cut), [EnemyLayer::Database(0), EnemyLayer::Stage]);
    let refs = cut[LEVEL]["enemyDbRefs"].as_array_mut().unwrap();
    refs.iter_mut().find(|r| r["id"] == SLIME).unwrap()["useDb"] = json!(false);
    assert_eq!(layers(&cut), [EnemyLayer::Stage]);
}

/// 2A2D7C8-854: assembly finds an enemy that the level describes itself, as the battle does. It has the data of its
/// row alone, unless a reference has its key.
#[test]
fn an_enemy_of_the_level_itself_has_its_parameters() {
    let level = std::fs::read("data/gamedata/levels/activities/act23side/level_act23side_01.json").unwrap();
    let level: Value = serde_json::from_slice(&level).unwrap();
    let mut row = level["enemies"][0].clone();
    row["talentBlackboard"] = json!([{"key": "T.a", "value": 1}]);
    let mut taken = row.clone();
    taken["key"] = json!(SLIME);
    let mut cut = CUT.clone();
    cut[LEVEL]["enemies"] = json!([row, taken]);
    let root = Root::write(&cut);
    let data = GameData::open(&root.0).unwrap();
    let of = |key| enemy_parameters(&data, UnitRef::StageEnemy { stage_id: ID, key });
    let own = of("enemy_1297_ymflag").unwrap();
    assert_eq!(own.prefab_key, "enemy_1297_ymflag");
    let layers = |own: EnemyParameters| match own.talent.source {
        Source::EnemyTalent { layers, .. } => layers,
        other => panic!("{other:?}"),
    };
    assert_eq!(layers(own), [EnemyLayer::Stage]);
    assert!(!layers(of(SLIME).unwrap()).contains(&EnemyLayer::Stage));
    assert!(of("enemy_1298_ymmonk").is_err());
}
