//! Exercise the component readers, not class constructors with made-up fields. The small export is
//! selected from the full scan; SKILL_PREFABS accepts the same format for a complete component census.
use super::shipped::Shipped;
use super::*;
use crate::engine::Blackboard;
use crate::parts::node::{User, node_name};
use crate::parts::{SKILL_BEHAVIOURS, SKILL_NODE_NAMES, SKILLS, TALENTS, find};

// Runtime tests vary only the inputs they distinguish, on top of complete serialized components.
fn record<T>(key: &str, changes: &[(&str, Value)], read: impl Fn(&Path, &Hierarchy<'_>) -> T) -> T {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/skill_prefabs");
    let mut result = None;
    Shipped::scan(&dir, Some(key), changes, |file, _, h| {
        result = Some(read(file, h))
    });
    result.unwrap_or_else(|| panic!("missing shipped prefab {key}"))
}

pub(crate) fn skill_part(key: &str, changes: &[(&str, Value)]) -> skill::SkillPart {
    record(&format!("skill/{key}"), changes, |file, h| {
        SkillPrefab::read(file, h)
            .unwrap()
            .part
            .unwrap_or_else(|e| panic!("{key}: {e:?}"))
    })
}

pub(crate) fn talent_part(
    key: &str,
    changes: &[(&str, Value)],
) -> Arc<dyn crate::entity::TalentClass> {
    record(key, changes, |_, h| {
        let talent = modes::lone_talent(h).unwrap().unwrap();
        Faults::read(|f| TalentPrefab::read(f, h, &talent))
            .unwrap()
            .class
    })
}

fn assert_class(name: &str, part: &dyn std::fmt::Debug) {
    let expected = match name {
        "CastSkill" => "Cast",
        "CastSkillWithCost" => "Cost(None)",
        "RetriggerableCastSkillWithCost" => "Cost(Some(",
        "ReplacementSkill" | "ReplacementSkillFixed" => "Next ",
        "CastSkillWithLimitTimes" => "Ammo ",
        "CastSkillWithSuspendable" => "Suspend ",
        "PassiveSkill" => "Passive ",
        "AutoCastablePassiveSkill" => "AutoPassive",
        "AppearSkill" | "MultiAppearSkill" => "Appear ",
        "ToggleSkill" => "Toggle ",
        "AttachOrDetachSkill" => "Attach ",
        "NextAtkAdditionSkill" => "Addition",
        "BuffDuringSkill" => "During",
        "BuffAfterSkill" => "After",
        "SkillProgressHooker" => "Progress ",
        "SkillSubTalents" => "SubTalents",
        "ModifySpDataAfterSkillCast" => "ModifySp ",
        "MarblesPhysicalTalent" => "Physical",
        "BurstCastSkill" => "Ammo ",
        "ChantWithProjectileBeforeSkill" => "Chant ",
        "ChantBeforeSkill" => "Chant ",
        "Talent" | "ConstrainedTalent" => "Ordinary",
        "SkillInfluencedTalent" => "Influenced",
        "SkillSyncedTalent" => "Synced",
        "TraitTalent" => "Trait(",
        "AppearTalent" => "Appear(",
        "AppearSyncedTalent" => "Presence",
        "RallyPointRebornTalent" | "DeckTalentToModifyCardData" | "SandboxHudPluginTalent" => {
            "Ordinary"
        }
        "CardBuffWithSkill" => "WithSkill(",
        "DeckManagedCardBuffTalent" => "Managed ",
        "FootBallHudPluginTalent" => "Bar",
        "SilenceableTalent" => "Silence(",
        "RebornTalent" | "ManualTriggerRebornTalent" => "Grant ",
        "ProbAdditionNextAtkTalent" | "ProbReplaceNextAtkTalent" => "Probability ",
        _ => panic!("missing runtime type for {name}"),
    };
    assert!(
        format!("{part:?}").starts_with(expected),
        "{name} built {part:?}"
    );
}

#[derive(Default)]
struct Count {
    loaded: usize,
    refused: BTreeMap<String, usize>,
}

fn nodes(value: &Value, visit: &mut impl FnMut(&str, &Value)) {
    match value {
        Value::Array(values) => values.iter().for_each(|v| nodes(v, visit)),
        Value::Object(map) => {
            if let Some(name) = map.get("$type").and_then(Value::as_str) {
                let class = node_name(name);
                if SKILL_NODE_NAMES.contains(&class) {
                    visit(class, value);
                }
            }
            map.values().for_each(|v| nodes(v, visit));
        }
        Value::String(text) if text.contains("Nodes+") => {
            if let Ok(v) = serde_json::from_str(text) {
                nodes(&v, visit);
            }
        }
        _ => {}
    }
}

#[test]
fn a_mode_and_a_subtalent_resolve_ranges_by_usage_before_projecting_the_board() {
    use crate::engine::BlackboardValue;
    use crate::entity::ModeRanges;
    use crate::stage::{
        Member,
        assembly::AssignmentPlan,
        parameters::{Conversion, MemberTables},
    };
    let log = Log::default();
    let tables = MemberTables::open(&log, Path::new("data")).unwrap();
    let m = Member {
        card: 1,
        character: "char_201_moeshd".into(),
        phase: 1,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        module: None,
    };
    let p = tables
        .convert(&log, &m, &tables.character_file, Conversion::default())
        .unwrap()
        .parameters;
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let graph = prefabs.graph(&log, &m.character).unwrap();
    let mut plan = AssignmentPlan {
        default_range: Some("default".into()),
        ranges: ModeRanges {
            index: 1,
            extra: vec![2],
            usage: 3,
            skill: Some("skill".into()),
            fallback: vec![None, Some("override".into()), None],
        },
        ..Default::default()
    };
    let mut row = p.talents[0].clone();
    row.range_id = None;
    let mut child = record("skill/skchr_shwaz_1", &[], |_, h| {
        modes::sub_talents(h).unwrap().remove(0)
    });
    child.write_range = true;
    child.borrow_range = true;
    let (working, range) = plan.talent(&p, graph, &child, &child.key, Some(1), &row);
    assert_eq!(range.as_deref(), Some("skill"));
    assert_eq!(working.text("projectile_range"), Some("skill"));
    assert_eq!(plan.ranges.get(1, 2), Some("skill"));
    assert_eq!(plan.ranges.get(1, 4), Some("override"));
    let all = modes::ModeIndices {
        index: -1,
        extra: vec![2],
    };
    assert!(all.feeds(1) && !all.lists(1));
    assert!(all.feeds(2) && all.lists(2));
    plan.ranges.index = -1;
    assert_eq!(plan.ranges.get(1, 1), Some("override"));
    assert_eq!(plan.ranges.get(2, 1), Some("skill"));
    assert_eq!(
        plan.talent(&p, graph, &child, &child.key, None, &row)
            .1
            .as_deref(),
        Some("default")
    );
    row.range_id = Some("row".into());
    assert_eq!(
        plan.talent(&p, graph, &child, &child.key, None, &row)
            .1
            .as_deref(),
        Some("row")
    );
    plan.skill
        .put("talent_range_flag", BlackboardValue::Number(1.));
    assert_eq!(
        plan.talent(&p, graph, &child, &child.key, None, &row)
            .1
            .as_deref(),
        Some("skill")
    );
}

#[test]
fn shipped_skill_components_and_nodes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::var_os("SKILL_PREFABS")
        .map_or_else(|| root.join("tests/skill_prefabs"), PathBuf::from);
    let shipped = Shipped::open();
    let file = shipped.buff_templates();
    let raw = Log::load(|log| log.json(&file)).unwrap();
    let mut totals: BTreeMap<_, Count> = SKILLS
        .iter()
        .map(|r| r.0)
        .chain(SKILL_BEHAVIOURS.iter().map(|r| r.0))
        .chain(TALENTS.iter().map(|r| r.0))
        .chain(SKILL_NODE_NAMES.iter().copied())
        // These rows have their own production-reader census in card_tests.
        .filter(|name| {
            !super::shipped::CARD_TALENTS
                .iter()
                .chain(super::shipped::CARD_QUERIES)
                .any(|r| r.0 == *name)
                && !super::shipped::NO_CARD_RECORD.iter().any(|r| r.0 == *name)
        })
        .map(|name| (name, Count::default()))
        .collect();
    let mut missed = BTreeSet::new();
    let mut count = |file: &Path, name: &str, result: Judged<()>| {
        let row = totals.get_mut(name).unwrap();
        match result {
            Ok(()) => {
                if row.loaded == 0 {
                    eprintln!("sample {name} {}", file.display());
                }
                row.loaded += 1;
            }
            Err(faults) => {
                for (field, rule) in &faults {
                    if rule.is_none() {
                        missed.insert(format!("{name}.{field}"));
                    }
                }
                eprintln!("refused {name} {} {faults:?}", file.display());
                *row.refused.entry(format!("{:?}", faults[0].1)).or_default() += 1;
            }
        }
    };
    let board = Blackboard::default();
    shipped
        .reads(&[], &board, |_, _, templates| {
            let mut scan = |file: &Path, value: &Value, h: Option<&Hierarchy<'_>>| {
                nodes(value, &mut |name, node| {
                    let one = Value::Array(vec![node.clone()]);
                    let result = Log::load(|log| {
                        let user = User {
                            log,
                            file,
                            path: name,
                        };
                        templates.ability_actions(Field::root(log, file, &one), &board, user)
                    });
                    result.unwrap_or_else(|e| panic!("{} {name}: {e}", file.display()));
                    count(file, name, Ok(()));
                });
                let Some(h) = h else { return };
                for c in h.components.values() {
                    let name = common::short(c.name);
                    if super::shipped::CARD_TALENTS
                        .iter()
                        .chain(super::shipped::CARD_QUERIES)
                        .any(|r| r.0 == name)
                        || super::shipped::NO_CARD_RECORD.iter().any(|r| r.0 == name)
                    {
                        continue;
                    }
                    if find(SKILLS, name).is_some() {
                        let skill = SkillPrefab::read(file, h).unwrap();
                        count(
                            file,
                            name,
                            skill.part.map(|part| {
                                assert_class(name, &part.class);
                                assert!(h.ids.contains_key(&part.main));
                                let parts = h.components.values().filter(|v| {
                                    v.owner == 0
                                        && find(SKILL_BEHAVIOURS, common::short(v.name)).is_some()
                                });
                                let parts: Vec<_> = parts.collect();
                                assert_eq!(
                                    part.behaviours.len(),
                                    parts.len(),
                                    "{} {name}",
                                    file.display()
                                );
                                for ((built, range), expected) in part.behaviours.iter().zip(parts)
                                {
                                    assert_class(common::short(expected.name), built);
                                    assert!(range.end <= part.requests.len());
                                }
                            }),
                        );
                    } else if let Some(reader) = find(SKILL_BEHAVIOURS, name) {
                        count(
                            file,
                            name,
                            Faults::read(|f| {
                                let mut requests = Vec::new();
                                let part = skill::behaviour(f, c, reader, &mut requests)?;
                                assert_class(name, &part);
                                Ok(())
                            }),
                        );
                    } else if find(TALENTS, name).is_some() {
                        let talent = modes::talent(h, c, &[], None).unwrap();
                        assert_eq!(talent.path_id, c.id);
                        assert_eq!(talent.class, c.name);
                        count(
                            file,
                            name,
                            Faults::read(|f| {
                                let part = TalentPrefab::read(f, h, &talent)?;
                                assert_class(name, &part.class);
                                Ok(())
                            }),
                        );
                    }
                }
            };
            scan(&file, &raw, None);
            Shipped::scan(&dir, None, &[], |file, value, h| scan(file, value, Some(h)));
            for key in [
                "skill/skchr_nearl2_2",
                "character/char_1014_nearl2",
                "token/token_10014_bstalk_crab",
                "token/trap_409_xbwood",
                "token/trap_494_xbasky",
            ] {
                Shipped::scan(
                    Path::new("tests/deploy_prefabs"),
                    Some(key),
                    &[],
                    |file, value, h| scan(file, value, Some(h)),
                );
            }
            // The only class that none of those has.
            let (all, ball) = (Path::new("prefab_data"), Some("enemy/enemy_4015_musucr"));
            Shipped::scan(all, ball, &[], |file, value, h| scan(file, value, Some(h)));
            Ok(())
        })
        .unwrap();
    let absent = [
        (
            "MarblesPhysicalTalent",
            "enemy_10111_ymgpck.json is exercised by physical_assignment_and_solid_policy_belong_to_one_enemy",
        ),
        (
            "BurstCastSkill",
            "skchr_angel2_1.json is not in the selected export",
        ),
        (
            "ChantWithProjectileBeforeSkill",
            "skchr_aglna2_2.json is not in the selected export",
        ),
        (
            "ToggleSkillWithEndAnimation",
            "skchr_lolxh_1.json is not in the selected export",
        ),
        (
            "NothinAdvancedToggleSkill",
            "skchr_nothin_2.json is not in the selected export",
        ),
        (
            "OxiFireRainSlotBehaviour",
            "no fire-rain skill or env_051 in the P5 export; opening_fire_rain exercises its reader",
        ),
        (
            "UnlockCharacterSkillProgress",
            "no instance in the exported action arrays or buff templates",
        ),
    ];
    for (name, row) in totals {
        eprintln!("class {name} {} {:?}", row.loaded, row.refused);
        if row.loaded == 0
            && (!row.refused.is_empty() || !absent.iter().any(|(class, _)| *class == name))
        {
            missed.insert(format!("no shipped {name} loaded"));
        }
    }
    assert!(missed.is_empty(), "{missed:#?}");
}
