use super::parameters::{Conversion, MemberTables};
use super::{Blackboard, BlackboardValue as Value, Member};
use crate::read::{Field, Log};
use std::path::Path;

fn numbers(values: &[(&str, f32)]) -> Blackboard {
    values
        .iter()
        .map(|&(key, v)| (key.into(), Value::Number(v)))
        .collect()
}

#[test]
fn a_renamed_module_talent_moves_behind_the_new_one() {
    let log = Log::default();
    let tables = MemberTables::open(&log, Path::new("data")).unwrap();
    let m = Member {
        card: 1,
        character: "char_213_mostma".into(),
        phase: 2,
        level: 60,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
        skin: None,
        module: Some(super::Module {
            id: "uniequip_003_mostma".into(),
            level: 2,
        }),
    };
    let parameters = tables
        .convert(&log, &m, &tables.character_file, Conversion::default())
        .unwrap()
        .parameters;
    let failures = log.failures();
    assert!(failures.is_empty(), "{failures:?}");
    // 2BD992C removes 1 before appending 1_override. Renaming in place gave 2,1_override,10.
    let keys: Vec<_> = parameters
        .talents
        .iter()
        .map(|t| t.prefab_key.as_deref().unwrap())
        .collect();
    assert_eq!(keys, ["2", "10", "1_override"]);
}

#[test]
fn master_copy_is_exact_then_overrides_run_in_input_order() {
    let log = Log::default();
    let tables = MemberTables::open(&log, Path::new("data")).unwrap();
    let m = Member {
        card: 1,
        character: "char_284_spot".into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let skill = numbers(&[("x", 42.)]);
    let first = numbers(&[("x", 1.)]);
    let last = numbers(&[("x", 2.)]);
    let id = "master_radian_6";
    // 2BD9A10/A38 branch to 2BD9BCC, not the next master. No nearest-level fallback.
    for key in [(id, 4), ("bad_id", 3), ("", 1)] {
        let log = Log::default();
        assert!(
            tables
                .convert(
                    &log,
                    &m,
                    &tables.character_file,
                    Conversion {
                        masters: &[key],
                        ..Default::default()
                    }
                )
                .is_err()
        );
        assert!(log.failures().iter().any(
            |e| matches!(e,crate::read::Failure::Refused{path,..} if path.contains("masterInfos"))
        ));
    }
    let config = Conversion {
        masters: &[(id, 1), (id, 3)],
        skill: Some(&skill),
        talents: &[("master_1", first), ("master_1", last)],
        game_tag: Some("mode"),
        map_tags: &["one", "two"],
        token: false,
    };
    assert!(config.accepts(false, Some("mode"), Some("two")));
    assert!(!config.accepts(true, None, None));
    assert!(!config.accepts(false, Some("other"), None));
    assert!(!config.accepts(false, None, Some("three")));
    let p = tables
        .convert(&log, &m, &tables.character_file, config)
        .unwrap()
        .parameters;
    let errors = log.failures();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        p.skill.as_ref().unwrap().board.blackboard.number("x"),
        Some(42.)
    );
    let values: Vec<_> = p
        .talents
        .iter()
        .filter(|t| t.prefab_key.as_deref() == Some("master_1"))
        .map(|t| {
            let b = &t.board.blackboard;
            (b.number("max_hp"), b.number("x"))
        })
        .collect();
    assert_eq!(values, [(Some(0.2), Some(2.)), (Some(0.3), Some(2.))]);
    assert_eq!(
        p.keyed("master_1")
            .unwrap()
            .board
            .blackboard
            .number("magic_resistance"),
        Some(15.)
    );
}

#[test]
fn scale_exclusions_and_independent_number_and_string_imports() {
    let raw = numbers(&[("duration", 3.), ("stun", 4.), ("atk", 1.25), ("def", 5.)]);
    let mut copy = raw.clone();
    let mut skill = numbers(&[("talent_scale", 2.)]);
    copy.scale_talent(&skill, None);
    assert_eq!(
        copy,
        numbers(&[("duration", 3.), ("stun", 4.), ("atk", 2.5), ("def", 10.)])
    );
    skill.put("scale_delta_to_one", Value::Number(0.2));
    let mut copy = raw.clone();
    copy.scale_talent(&skill, Some(&["atk".into()]));
    assert_eq!(copy.number("atk").unwrap().to_bits(), 1.05f32.to_bits());
    assert_eq!(copy.number("def"), Some(5.));
    let log = Log::default();
    let v = serde_json::json!([{"key":"talent@key","value":7,"valueStr":"s"},{"key":"talent@atk","value":0.8}]);
    let input = Blackboard::read(&Field::root(&log, Path::new("skill"), &v)).unwrap();
    let mut sub = raw.clone();
    sub.import(&input, "talent@", true, false);
    assert_eq!(sub.number("key"), Some(7.));
    assert_eq!(sub.text("key"), None);
    assert_eq!(sub.number("atk"), Some(0.8));
    assert_eq!(raw.number("atk"), Some(1.25));
    copy.import(&input, "talent@", true, true);
    // Ordinary numeric lookup skips the string; only a prefix write sees its zero numeric slot.
    assert_eq!(copy.number("key"), None);
    assert_eq!(copy.text("key"), Some("s"));
    let mut numeric = Blackboard::default();
    numeric.import(&copy, "", true, false);
    assert_eq!(numeric.number("key"), Some(0.));
}
