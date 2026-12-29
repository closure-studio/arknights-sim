//! What potential ranks and a module give a member, and the tiles that take an operator.
//! Croissant E2 L80 at full trust has 3520 + 150 HP, 380 ATK, 710 + 60 DEF, cost 22, block 3 and a
//! redeploy time of 70 s.
use crate::common::{
    CHARS, CUT, FORMS, ID, LEVEL, MIRROR, MODULE_LEVELS, MODULES, PREFABS, Root, only, replay,
    shipped,
};
use arknights_sim::engine::BattleController;
use arknights_sim::stage::{
    BlackboardValue as V, GameData, GridPosition, Input, Member, MemberParameters, Module,
    Operation, Parameters, Run, Source, UnitRef,
};
use arknights_sim::trace::{Event, Trace};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

pub(super) const CROISSANT: &str = "char_201_moeshd";
pub(super) const BOOTS: &str = "uniequip_002_moeshd";
const BADGE: &str = "uniequip_001_moeshd";
const SPECTER: &str = "char_143_ghost";
const HP: usize = 0;
const DEF: usize = 2;
const COST: usize = 4;
const MOVE_SPEED: usize = 6;
const BLOCK: usize = 5;
const RESPAWN: usize = 21;

/// No talents and no module parts, which hold some of them: nothing here asks for their templates.
static FIXTURE: LazyLock<Value> = LazyLock::new(|| {
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(format!("data/{file}")).unwrap()).unwrap()
    };
    let mut cut = CUT.clone();
    cut[CHARS][CROISSANT] = read(CHARS)[CROISSANT].clone();
    cut[CHARS][CROISSANT]["talents"] = Value::Null;
    for id in [BOOTS, BADGE] {
        cut[MODULES]["equipDict"][id] = read(MODULES)["equipDict"][id].clone();
    }
    cut[MODULE_LEVELS][BOOTS] = read(MODULE_LEVELS)[BOOTS].clone();
    for level in 0..3 {
        cut[MODULE_LEVELS][BOOTS]["phases"][level]["parts"] = json!([]);
    }
    let ranges = "excel/range_table.json";
    cut[ranges] = read(ranges);
    cut[LEVEL]["options"]["initialCost"] = json!(98);
    cut
});

fn croissant(potential: u32, module: Option<(&str, i32)>) -> Member {
    Member {
        card: 1,
        character: CROISSANT.into(),
        phase: 2,
        level: 80,
        favor: 50,
        potential,
        skill: -1,
        skill_level: 0,
        module: module.map(|(id, level)| Module {
            id: id.into(),
            level,
        }),
    }
}

/// `(frame, op)` on one tile.
fn load(cut: &Value, m: &Member, ops: &[(u32, u8)]) -> Result<Run, String> {
    let operation = |&(frame, op): &(u32, u8)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op,
        card: 1,
        tile: GridPosition { row: 3, col: 5 },
        direction: 0,
    };
    let input = Input {
        squad: vec![m.clone()],
        operations: ops.iter().map(operation).collect(),
    };
    let root = Root::write(cut);
    let data = GameData::open(&root.0).map_err(|e| e.to_string())?;
    Run::load(&data, ID, &PREFABS, &input).map_err(|e| e.to_string())
}

fn play(cut: &Value, m: &Member, ops: &[(u32, u8)], end: u32) -> BattleController {
    let run = load(cut, m, ops).unwrap_or_else(|e| panic!("{e}"));
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, end);
    battle
}

/// HP, DEF, cost, block count and redeploy time as the operator is born with them.
fn panel(cut: &Value, m: &Member) -> [f64; 5] {
    let battle = play(cut, m, &[(1, 0)], 1);
    let mut events = battle.trace().unwrap().iter().map(|r| &r.event);
    let slots = events.find_map(|e| match e {
        Event::Init { slots, .. } => Some(slots.0),
        _ => None,
    });
    let slots = slots.expect("the operator is deployed");
    [HP, DEF, COST, BLOCK, RESPAWN].map(|slot| slots[slot] as f64 / 4294967296.)
}

fn parameters(data: &GameData, m: &Member) -> Result<MemberParameters, String> {
    let unit = data.assemble(&PREFABS, UnitRef::Member(m));
    match unit.map_err(|e| e.to_string())?.parameters {
        Parameters::Member(p) => Ok(*p),
        other => panic!("{other:?}"),
    }
}

fn rejected(cut: &Value, m: &Member, path: &str) {
    let error = load(cut, m, &[(1, 0)]).err();
    let error = error.unwrap_or_else(|| panic!("accepted, expected {path}"));
    assert!(error.contains(&format!("{path}: ")), "{error}");
}

#[test]
fn ranks_and_the_module_add_to_the_panel_after_trust() {
    for (potential, def, cost, respawn) in [
        (0, 770., 22., 70.),
        (1, 770., 21., 70.),
        (2, 770., 21., 66.),
        (3, 796., 21., 66.),
        (4, 796., 21., 66.),
        (5, 796., 20., 66.),
    ] {
        let m = croissant(potential, None);
        assert_eq!(panel(&FIXTURE, &m), [3670., def, cost, 3., respawn]);
    }
    for (level, hp, def) in [(1, 3850., 846.), (2, 3945., 856.), (3, 4020., 864.)] {
        let m = croissant(5, Some((BOOTS, level)));
        assert_eq!(panel(&FIXTURE, &m), [hp, def, 20., 4., 66.]);
    }
    // The badge is legal and gives nothing.
    let m = croissant(5, Some((BADGE, 1)));
    assert_eq!(panel(&FIXTURE, &m), panel(&FIXTURE, &croissant(5, None)));
}

/// The modifier of one of Croissant's ranks.
fn modifier(cut: &mut Value, rank: usize) -> &mut Value {
    &mut cut[CHARS][CROISSANT]["potentialRanks"][rank]["buff"]["attributes"]["attributeModifiers"]
        [0]
}

#[test]
fn a_changed_attribute_is_clamped_and_rounded_once_after_every_addition() {
    let mut cut = FIXTURE.clone();
    let module = &mut cut[MODULE_LEVELS][BOOTS]["phases"][0]["attributeBlackboard"];
    *module = json!([{"key": "def", "value": 0.375}, {"key": "cost", "value": 30}]);
    modifier(&mut cut, 0)["value"] = json!(-30);
    modifier(&mut cut, 2)["value"] = json!(0.375);
    // 770 + 0.375 rounds to 770, and with both to 771.
    let of = |potential, module| panel(&cut, &croissant(potential, module));
    assert_eq!(of(3, None), [3670., 770., 0., 3., 66.]);
    assert_eq!(of(3, Some((BOOTS, 1))), [3670., 771., 22., 3., 66.]);
}

#[test]
fn the_price_the_refund_and_the_redeploy_time_follow_the_ranks() {
    let mut cut = FIXTURE.clone();
    for frame in 0..2 {
        cut[CHARS][CROISSANT]["phases"][2]["attributesKeyFrames"][frame]["data"]["respawnTime"] =
            json!(5);
    }
    let ops = [(1, 0), (10, 1), (100, 0), (110, 1), (200, 0), (210, 1)];
    // Rank 4 costs 21, then 31.5, then 42. Its second deployment refunds half of the 31.
    let battle = play(&cut, &croissant(4, None), &ops, 260);
    let records = battle.trace().unwrap().iter();
    let mods = records.clone().filter_map(|r| match r.event {
        Event::CostMod { delta, .. } => Some(delta),
        _ => None,
    });
    assert_eq!(mods.collect::<Vec<_>>(), [-21, 10, -31, 15, -42, 21]);
    // 5 - 4 seconds from the frame after the withdrawal: 30 frames are 16 raw less than a second.
    let ready = records.filter_map(|r| match r.event {
        Event::Card { from: 3, to: 1, .. } => Some(r.frame),
        _ => None,
    });
    assert_eq!(ready.collect::<Vec<_>>(), [41, 141, 241]);
}

#[test]
fn a_rank_is_refused_by_the_path_of_what_the_tables_do_not_contain() {
    let ranks = format!("{CHARS}: {CROISSANT}.potentialRanks[2]");
    let list = format!("{ranks}.buff.attributes.attributeModifiers[0]");
    for (field, value) in [
        ("attributeType", json!(999)),
        ("attributeType", json!(-1)),
        ("formulaItem", json!(4)),
    ] {
        let mut cut = FIXTURE.clone();
        modifier(&mut cut, 2)[field] = value;
        rejected(&cut, &croissant(3, None), &format!("{list}.{field}"));
        // A rank that the member does not have is not read.
        load(&cut, &croissant(2, None), &[(1, 0)]).unwrap();
    }
    let mut cut = FIXTURE.clone();
    cut[CHARS][CROISSANT]["potentialRanks"][2]["type"] = json!(2);
    rejected(&cut, &croissant(3, None), &format!("{ranks}.type"));
    let mut cut = FIXTURE.clone();
    let attributes = &mut cut[CHARS][CROISSANT]["potentialRanks"][2]["buff"]["attributes"];
    attributes["abnormalFlags"] = json!([0]);
    let m = croissant(3, None);
    let actual = panel(&FIXTURE, &m);
    assert_eq!(panel(&cut, &m), actual);
    for key in ["loadFromBlackboard", "fetchBaseValueFromSourceEntity"] {
        modifier(&mut cut, 2)[key] = json!(true);
        assert_eq!(panel(&cut, &m), actual);
    }
    rejected(&FIXTURE, &croissant(6, None), "squad[1].potential");
}

#[test]
fn a_module_that_the_member_cannot_have_is_refused() {
    let mut cut = FIXTURE.clone();
    let modules = &mut cut[MODULES]["equipDict"];
    modules["other"] = modules[BOOTS].clone();
    modules["other"]["charId"] = json!(SPECTER);
    for (id, level, path) in [
        ("uniequip_009_moeshd", 1, "squad[1].module.id"),
        ("other", 1, "squad[1].module.id"),
        (BOOTS, 0, "squad[1].module.level"),
        (BOOTS, 4, "squad[1].module.level"),
        (BADGE, 0, "squad[1].module.level"),
        (BADGE, 2, "squad[1].module.level"),
    ] {
        rejected(&cut, &croissant(0, Some((id, level))), path);
    }
    // Its condition is E2 L50.
    let at = |phase, level| Member {
        phase,
        level,
        ..croissant(0, Some((BOOTS, 1)))
    };
    load(&cut, &at(2, 50), &[(1, 0)]).unwrap();
    for m in [at(2, 49), at(1, 70)] {
        rejected(&cut, &m, "squad[1].module.id");
    }
}

fn part(target: &str, talents: Value, traits: Value) -> Value {
    json!({
        "resKey": null, "target": target, "isToken": false, "validInGameTag": null,
        "validInMapTag": null, "addOrOverrideTalentDataBundle": {"candidates": talents},
        "overrideTraitDataBundle": {"candidates": traits}
    })
}

fn candidate(key: Value, rank: u32, prob: f32) -> Value {
    json!({
        "unlockCondition": {"phase": 2, "level": 50}, "requiredPotentialRank": rank,
        "prefabKey": key, "rangeId": null, "blackboard": [{"key": "prob", "value": prob}]
    })
}

#[test]
fn a_module_part_that_no_run_supports_is_refused_by_its_path() {
    let level = format!("{MODULE_LEVELS}: {BOOTS}.phases[0]");
    let with = |value: Value| {
        let mut cut = FIXTURE.clone();
        cut[MODULE_LEVELS][BOOTS]["phases"][0]["parts"] = json!([value]);
        cut
    };
    let brings = |target, traits| {
        let mut part = part(target, Value::Null, traits);
        part["resKey"] = json!("moeshd_equip_1_1_p1");
        part
    };
    let mut locked = candidate(Value::Null, 0, 0.5);
    locked["unlockCondition"]["level"] = json!(81);
    let open = json!([candidate(Value::Null, 0, 0.5)]);
    let mut modes = candidate(json!("1"), 0, 0.5);
    modes["validModeIndices"] = json!([1]);
    for (value, path) in [
        // The export has no such module part.
        (brings("TRAIT", open.clone()), "parts[0].resKey"),
        (part("TRAIT", Value::Null, open.clone()), "parts[0].resKey"),
        (brings("TRAIT_DATA_ONLY", open), "parts[0].resKey"),
        (part("UNKNOWN", Value::Null, json!([])), "parts[0].target"),
    ] {
        let m = croissant(0, Some((BOOTS, 1)));
        rejected(&with(value), &m, &format!("{level}.{path}"));
    }
    for value in [
        brings("TRAIT", json!([locked])),
        part("OVERWRITE_BATTLE_DATA", Value::Null, json!([])),
        part("TALENT_DATA_ONLY", json!([modes]), Value::Null),
    ] {
        load(&with(value), &croissant(0, Some((BOOTS, 1))), &[(1, 0)]).unwrap();
    }
    let mut cut = FIXTURE.clone();
    let board = &mut cut[MODULE_LEVELS][BOOTS]["phases"][0]["attributeBlackboard"];
    board[1]["key"] = json!("move_speed");
    let more = board[1]["value"].as_f64().unwrap();
    // It is one more number of the operator, although no operator walks.
    let slots = |cut: &Value| {
        let battle = play(cut, &croissant(0, Some((BOOTS, 1))), &[(1, 0)], 1);
        let mut events = battle.trace().unwrap().iter().map(|r| &r.event);
        let slots = events.find_map(|e| match e {
            Event::Init { slots, .. } => Some(slots.0),
            _ => None,
        });
        slots.unwrap()
    };
    let changed = slots(&cut)[MOVE_SPEED] - slots(&FIXTURE)[MOVE_SPEED];
    assert!(
        (changed as f64 / 4294967296. - more).abs() < 1e-6,
        "{changed} {more}"
    );
    let board = &mut cut[MODULE_LEVELS][BOOTS]["phases"][0]["attributeBlackboard"];
    board[1]["key"] = json!("no_such_attribute");
    let path = format!("{level}.attributeBlackboard[no_such_attribute]");
    rejected(&cut, &croissant(0, Some((BOOTS, 1))), &path);
}

#[test]
fn candidates_of_a_module_stand_in_the_list_of_the_member() {
    let talents = |data: &GameData, m: &Member| {
        let talents = parameters(data, m).unwrap().talents.into_iter();
        let talents = talents.map(|c| {
            let (_, prob) = &c.board.blackboard.entries()[0];
            (c.prefab_key, prob.clone(), c.board.source)
        });
        talents.collect::<Vec<_>>()
    };
    // The first level of the boots only describes the block count; the others replace talent "1".
    let own = |candidate| Source::Talent {
        character: CROISSANT.into(),
        talent: 0,
        candidate,
    };
    let of = |phase, part, of_trait, candidate| Source::Module {
        module: BOOTS.into(),
        phase,
        part,
        of_trait,
        candidate,
    };
    let boots = |phase, candidate| of(phase, 1, false, candidate);
    assert_eq!(
        boots(2, 1).to_string(),
        format!("{BOOTS}.phases[2].parts[1].addOrOverrideTalentDataBundle.candidates[1]")
    );
    for (rank, level, prob, source) in [
        (0, 1, 0.2, own(2)),
        (4, 1, 0.23, own(3)),
        (3, 2, 0.24, boots(1, 0)),
        (4, 2, 0.27, boots(1, 1)),
        (5, 3, 0.3, boots(2, 1)),
    ] {
        let m = croissant(rank, Some((BOOTS, level)));
        let expected = (Some("1".into()), V::Number(prob), source);
        assert_eq!(talents(&MIRROR, &m), [expected]);
    }

    // A new key adds, a part for another place is skipped, and a trait replaces the character's.
    let mut cut = FIXTURE.clone();
    let row = |key: &str, prob| json!([candidate(json!(key), 0, prob)]);
    cut[CHARS][CROISSANT]["talents"] = json!([
        {"candidates": row("1", 0.1)}, {"candidates": row("2", 0.2)}
    ]);
    cut[CHARS][CROISSANT]["trait"] = json!({"candidates": [candidate(Value::Null, 0, 0.3)]});
    let mut parts = vec![
        part("TALENT_DATA_ONLY", row("1", 0.4), Value::Null),
        part("TALENT_DATA_ONLY", row("3", 0.5), Value::Null),
        part(
            "TRAIT_DATA_ONLY",
            Value::Null,
            json!([candidate(Value::Null, 0, 0.6)]),
        ),
        // Locked by its rank.
        part(
            "TRAIT_DATA_ONLY",
            Value::Null,
            json!([candidate(Value::Null, 5, 0.9)]),
        ),
    ];
    for (field, value) in [
        ("isToken", json!(true)),
        ("validInGameTag", json!("roguelike")),
        ("validInMapTag", json!("rogue_6")),
    ] {
        let mut other = part("TALENT_DATA_ONLY", row("4", 0.9), Value::Null);
        other[field] = value;
        parts.push(other);
    }
    cut[MODULE_LEVELS][BOOTS]["phases"][0]["parts"] = json!(parts);
    let root = Root::write(&cut);
    let data = GameData::open(&root.0).unwrap();
    let m = croissant(0, Some((BOOTS, 1)));
    let found = talents(&data, &m).into_iter();
    let found = found.map(|(key, prob, _)| (key.unwrap(), prob));
    let expected = [("2", 0.2), ("1", 0.4), ("3", 0.5)];
    assert_eq!(
        found.collect::<Vec<_>>(),
        expected.map(|(key, prob)| (key.to_owned(), V::Number(prob)))
    );
    let own = Source::Trait {
        character: CROISSANT.into(),
        candidate: 0,
    };
    let boots = of(0, 2, true, 0);
    assert_eq!(
        boots.to_string(),
        format!("{BOOTS}.phases[0].parts[2].overrideTraitDataBundle.candidates[0]")
    );
    for (m, prob, source) in [(m, 0.6, boots), (croissant(0, None), 0.3, own)] {
        let board = parameters(&data, &m)
            .unwrap()
            .trait_candidate
            .unwrap()
            .board;
        assert_eq!(board.blackboard.number("prob"), Some(prob));
        assert_eq!(board.source, source);
    }
}

/// The header names the form of an operator (tmplId), by which native finds its row, skills and modules
/// (4633324). In the battle all forms have the ID of the operator (2B5FC98), which the rows name.
#[test]
fn a_form_brings_its_own_kit_and_fights_under_the_id_of_the_operator() {
    let squad = |member: &str| {
        let head = format!("trace 3 test\nstage {ID}\nrun seed=0\nmember 2147483649 {member}\n");
        let ops = "op 3f800000 0 2147483649 3 5 1\nop 40000000 1 2147483649 3 5 1\n";
        Trace::parse(&(head + ops)).unwrap().header.input
    };
    let medic = squad("char_1037_amiya3 2 80 100 5 0 10 uniequip_002_amiya3 3");
    let own = parameters(&MIRROR, &medic.squad[0]).unwrap();
    let skill = own.skill.unwrap().board.source;
    let expected = Source::Skill {
        id: "skchr_amiya3_1".into(),
        level: 10,
    };
    assert_eq!(skill, expected);
    let of_module = |board: &Source| matches!(board, Source::Module { module, phase: 2, .. } if module == "uniequip_002_amiya3");
    assert!(own.talents.iter().any(|t| of_module(&t.board.source)));
    // One of her parts has no class yet. Nothing else keeps her out.
    let refused = only(Run::load(&MIRROR, ID, &PREFABS, &medic)).to_string();
    let part = "char_1037_amiya3._commonAbilities[0]_selector.AdvancedSelectorWithAbnormalFlag";
    assert!(refused.contains(part), "{refused}");

    let guard = squad("char_1001_amiya2 2 80 50 5 0 7");
    let root = Root::write(&FIXTURE);
    let run = Run::load(&root.data(), ID, &PREFABS, &guard).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 70);
    let named = battle
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match &r.event {
            Event::Deploy { character, .. } => Some(character.as_str()),
            Event::Log { source, .. } if source.kind == 1 => Some(source.key.as_str()),
            _ => None,
        });
    assert_eq!(named.collect::<Vec<_>>(), ["char_002_amiya"; 2]);

    // Without a key of its own a form has the prefab of that ID (2BD9064).
    let mut cut = FIXTURE.clone();
    cut[FORMS]["patchChars"] = shipped(FORMS, "patchChars");
    let phase = &mut cut[FORMS]["patchChars"]["char_1001_amiya2"]["phases"][2];
    phase["characterPrefabKey"] = Value::Null;
    let root = Root::write(&cut);
    let refused = only(Run::load(&root.data(), ID, &PREFABS, &guard)).to_string();
    let path = format!("{FORMS}: char_1001_amiya2.phases[2].characterPrefabKey");
    assert!(refused.contains(&path), "{refused}");
}

#[test]
fn a_tile_with_another_condition_takes_no_operator() {
    let with = |mask: Option<i32>| {
        let mut cut = FIXTURE.clone();
        let map = &mut cut[LEVEL]["mapData"];
        let rows = map["map"].as_array().unwrap().len();
        // Rows count from the bottom.
        let index = map["map"][rows - 1 - 3][5].as_u64().unwrap() as usize;
        let tile = map["tiles"][index].as_object_mut().unwrap();
        tile.remove("advancedBuildableMask");
        if let Some(mask) = mask {
            tile.insert("advancedBuildableMask".into(), json!(mask));
        }
        cut
    };
    let ops = [(1, 0), (10, 1), (20, 0)];
    let deltas = |mask| {
        let battle = play(&with(mask), &croissant(0, None), &ops, 40);
        let records = battle.trace().unwrap().iter();
        let cost = |e: &Event| matches!(e, Event::CostMod { .. } | Event::Deploy { .. });
        let count = records.filter(|r| cost(&r.event)).count();
        (count, battle.game().unwrap().cost())
    };
    for mask in [None, Some(0), Some(1)] {
        assert_eq!(deltas(mask).0, 3, "{mask:?}");
    }
    // The spawn only stays in the queue, as one without a free place does.
    for mask in [2, 3, 24, -1] {
        assert_eq!(deltas(Some(mask)), (0, 99), "{mask}");
        let root = Root::write(&with(Some(mask)));
        root.load(&PREFABS).unwrap_or_else(|e| panic!("{e}"));
    }
}
