//! Numeric witnesses from the selected export. No script is synthesized for an exported class.
use super::shipped::{CARD_QUERIES, CARD_TALENTS, DEVICE_ROOTS, NO_CARD_RECORD, Shipped};
use super::*;
use crate::engine::{Blackboard, BlackboardValue};
use crate::parts::{SELECTORS, TALENTS, VALIDATORS, find};
use serde_json::json;

fn record<T>(key: &str, read: impl Fn(&Path, &Hierarchy<'_>) -> T) -> T {
    let mut result = None;
    Shipped::scan(
        Path::new("tests/prefab_data"),
        Some(key),
        &[],
        |file, _, h| result = Some(read(file, h)),
    );
    result.unwrap_or_else(|| panic!("missing shipped {key}"))
}
#[test]
fn exported_card_triggers_and_tagged_selector() {
    for (name, key, id, kind) in [
        (
            "CardWithProperCountTrigger",
            "enemy/enemy_1570_ymgscm",
            6601271485310202923_i64,
            "Count(\"trap_255_pckzhn\", 0, 1)",
        ),
        (
            "GainCardTrigger",
            "enemy/enemy_6004_pleslm",
            -1162923217682253764,
            "Gain(\"trap_073_btauntcard\", true)",
        ),
        (
            "DeckCardAddBuffTrigger",
            "enemy/enemy_6005_llstone",
            -8787736926507324693,
            "Buff(\"llstone_card_durance\", true, true, true)",
        ),
        (
            "AdvancedSelectorWithTagAndBuffKey",
            "enemy/enemy_10003_trwlpl",
            4952523694611373630,
            "Tagged {",
        ),
    ] {
        record(key, |_, h| {
            assert_eq!(common::short(h.components[&h.ids[&id]].name), name);
            let class = Faults::read(|f| {
                if name.ends_with("Trigger") {
                    let mut searches = crate::entity::Searches::default();
                    search::any_trigger(f, h, id)?.set_up(&mut searches);
                    Ok(format!("{:?}", searches.triggers[0].class))
                } else {
                    let data = search::selector(f, h, Some(id), false)?.search();
                    assert!(data.range.is_some());
                    Ok(format!("{:?}", data.class))
                }
            })
            .unwrap();
            assert!(class.starts_with(kind), "{class}");
        });
    }
}
#[test]
fn exported_device_classes_read_their_virtual_policy() {
    let mut failures = Vec::new();
    for &(name, key) in DEVICE_ROOTS {
        let (_, _, read) = UNITS.iter().find(|r| common::short(r.0) == name).unwrap();
        let result = record(key, |_, h| {
            let root = h
                .components
                .values()
                .find(|c| common::short(c.name) == name)
                .unwrap();
            Faults::read(|f| read(&mut Raw(f, &root.data)))
        });
        match result {
            Ok(class) => {
                let t = class.token_data().unwrap();
                assert_eq!(
                    (t.trap, t.rally, t.resource),
                    (
                        !matches!(name, "Token" | "PropLikeStaticBlockToken"),
                        name == "RallyPoint",
                        name == "SandboxResTrap"
                    ),
                    "{name}"
                );
            }
            Err(e) => failures.push((name, e)),
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
#[test]
fn exported_deck_talents_and_link_queries() {
    let mut failures = Vec::new();
    for &(name, key, expected) in CARD_TALENTS.iter().chain(CARD_QUERIES) {
        let result = record(key, |file, h| {
            let c = h
                .components
                .values()
                .find(|c| common::short(c.name) == name)
                .unwrap();
            if name == "CastTokenSkill" {
                return SkillPrefab::read(file, h)
                    .unwrap()
                    .part
                    .map(|s| format!("{:?}", s.class));
            }
            Faults::read(|f| {
                if find(TALENTS, name).is_some() {
                    let t = modes::talent(h, c, &[], None).unwrap();
                    let part = TalentPrefab::read(f, h, &t)?;
                    assert_eq!(
                        part.class.deck_modifier().is_some(),
                        name.starts_with("Deck")
                    );
                    Ok(format!("{:?}", part.class))
                } else if find(SELECTORS, name).is_some() {
                    Ok(format!(
                        "{:?}",
                        search::selector(f, h, Some(c.id), false)?.search().class
                    ))
                } else if find(VALIDATORS, name).is_some() {
                    Ok(format!(
                        "{:?}",
                        ability::read_validator(f, h, c, None, &mut Vec::new())?.class
                    ))
                } else {
                    Ok(format!("{:?}", search::range(f, h, c.owner)?.1.class))
                }
            })
        });
        match result {
            Ok(class) => assert!(class.contains(expected), "{name}: {class}"),
            Err(why) => failures.push((name, why)),
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
#[test]
fn no_serialized_script_is_claimed_for_a_constructed_part() {
    let p = PrefabData::open(Path::new("tests/prefab_data")).unwrap();
    for &(name, why) in NO_CARD_RECORD {
        assert!(
            !p.schema.keys().any(|key| common::short(key) == name),
            "{name}: update {why}"
        );
    }
    for name in ["PropLikeTrap", "SandboxV3ResTrap"] {
        let read = UNITS.iter().find(|r| common::short(r.0) == name).unwrap().2;
        let class = record("token/token_10000_silent_healrb", |_, h| {
            let trap = h
                .components
                .values()
                .find(|c| common::short(c.name) == "Trap")
                .unwrap();
            Faults::read(|f| read(&mut Raw(f, &trap.data))).unwrap()
        });
        assert_eq!(
            class.token_data().unwrap().resource,
            name == "SandboxV3ResTrap"
        );
    }
    for (name, fields) in [
        ("DeckTalentToModifyRespawnMaxMultiplier", json!({})),
        (
            "TokenCardBuffConditionAvailableTalent",
            json!({"_cardBuffKey":"deny","_hostAllowMark":"allow"}),
        ),
    ] {
        Log::load(|log| {
            let mut raw = Field::root(log, Path::new(name), &fields).object()?;
            let class = find(TALENTS, name).unwrap()(&mut raw, &mut Vec::new())?;
            assert_eq!(class.deck_modifier().is_some(), name.starts_with("Deck"));
            raw.close();
            Ok(())
        })
        .unwrap();
    }
    // GetEnemyDbRefListFromTalentData 2BF9DC8.
    let class = Log::load(|log| {
        let fields = json!({});
        let mut raw = Field::root(log, Path::new("test"), &fields).object()?;
        find(TALENTS, "DeckTakeExtraEnemyTalent").unwrap()(&mut raw, &mut Vec::new())
    });
    let class = class.unwrap();
    let mut board = Blackboard::default();
    assert!(class.extra_enemies(&board).is_empty());
    let keys = BlackboardValue::String("enemy_a|enemy_b".into());
    board.put("take_extra_enemy_key", keys);
    assert_eq!(class.extra_enemies(&board), ["enemy_a", "enemy_b"]);
}
#[test]
fn inline_tile_condition_reads_the_complete_mask() {
    use crate::parts::tile::BUILD_CONDITIONS;
    let rows = super::shipped::BUILD_GATES;
    assert!(
        rows.iter()
            .map(|r| r.0)
            .eq(BUILD_CONDITIONS.iter().map(|r| r.0))
    );
    let root = rows[0].1.split_once('/').unwrap().1;
    let p = PrefabData::open(Path::new("tests/prefab_data")).unwrap();
    let deployment = p.deployment(root);
    let [gate] = deployment.conditions.as_slice() else {
        panic!("expected one build condition")
    };
    assert!(format!("{gate:?}").contains("passable: Some(1)"));
}
