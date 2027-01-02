//! Exercise component readers on named manifest entries.
use super::shipped::Shipped;
use super::*;
use crate::engine::Blackboard;
use crate::parts::node::{User, node_name};
use crate::parts::{SKILL_BEHAVIOURS, SKILL_NODE_NAMES, SKILLS, TALENTS, find};

// Runtime tests vary only the inputs they distinguish, on top of complete serialized components.
fn record<T>(key: &str, changes: &[(&str, Value)], read: impl Fn(&Path, &Hierarchy<'_>) -> T) -> T {
    Shipped::sample(key, changes, |file, _, h| read(file, h))
}

pub(crate) fn skill_part(key: &str, changes: &[(&str, Value)]) -> skill::SkillPart {
    record(&format!("skill/{key}"), changes, |file, h| {
        SkillPrefab::read(file, h)
            .unwrap()
            .part
            .unwrap_or_else(|e| panic!("{key}: {e:?}"))
    })
}

/// The first behaviour beside a skill and how many buffs it gives. The rest of the prefab may be unsupported.
pub(crate) fn skill_behaviour(
    key: &str,
    changes: &[(&str, Value)],
) -> (Arc<dyn crate::entity::SkillBehaviour>, usize) {
    record(&format!("skill/{key}"), changes, |_, h| {
        let mut roots = h.components.values().filter(|c| c.owner == 0);
        let (c, reader) = roots
            .find_map(|c| Some((c, find(SKILL_BEHAVIOURS, common::short(c.name))?)))
            .unwrap();
        let mut buffs = Vec::new();
        let part = Faults::read(|f| skill::behaviour(f, h, c, reader, &mut buffs)).unwrap();
        (part, buffs.len())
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
        "UlpiaS3CastSkill" | "DemetrS3CastSkill" => "Respawning(",
        "Chen3S2CastSkill" => "Redeploy ",
        "CastSkillWithCost" => "Cost(None)",
        "RetriggerableCastSkillWithCost" => "Cost(Some(",
        "ReplacementSkill" | "ReplacementSkillFixed" | "ReplacementSkillAsAttack" => "Next ",
        "CastSkillWithLimitTimes" => "Ammo ",
        "CastSkillWithSuspendable" => "Suspend ",
        "PassiveSkill" => "Passive ",
        "AutoCastablePassiveSkill" => "AutoPassive",
        "AppearSkill" | "MultiAppearSkill" => "Appear ",
        "ToggleSkill" | "ToggleSkillWithEndAnimation" | "NothinAdvancedToggleSkill" => "Toggle ",
        "OxiFireRainSlotBehaviour" => "FireRainSlot",
        "FeverCommonBehaviour" => "Fever ",
        "AttachOrDetachSkill" => "Attach ",
        "NextAtkAdditionSkill" => "Addition",
        "BuffDuringSkill" => "During",
        "BuffAfterSkill" => "After",
        "SkillProgressHooker" => "Progress ",
        "SkillSubTalents" => "SubTalents",
        "ReadySkillEffect" => "Ready",
        "MoveLikeRespawnByProjectileBehaviour" => "MoveLikeRespawn",
        "Kalts2StatesRecorder" => "Recorder(",
        "ModifySpDataAfterSkillCast" => "ModifySp ",
        "MarblesPhysicalTalent" => "Physical",
        "BurstCastSkill" => "Ammo ",
        "WangS3CastSkillWithLimitTimes" => "Stones ",
        "ChantWithProjectileBeforeSkill" => "Chant ",
        "ChantBeforeSkill" => "Chant ",
        "Talent" | "ConstrainedTalent" | "HlslpSpHudPluginTalent" => "Ordinary",
        "EnergyHudPluginTalent" | "CardIconWithNumPluginTalent" => "Ordinary",
        "BuffBlackboardStateHudPluginTalent" => "Ordinary",
        "HunterBulletBarPluginTalent" => "Ordinary",
        "CommonUICardPluginTalent" | "Svash2Skchr3CardIconPluginTalent" => "Ordinary",
        "LpeoplFearHudPluginTalent" => "Ordinary",
        "SkillInfluencedTalent" => "Influenced",
        "SkillSyncedTalent" => "Synced",
        "TraitTalent" => "Trait(",
        "ComposedRangeTalent" => "Composed ",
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

/// 26877B8 against 2A55B28.
#[test]
fn only_a_skill_that_stands_for_the_attack_is_of_its_family() {
    use crate::entity::Family;
    assert_eq!(skill_part("skchr_gnosis_1", &[]).family, Family::Attack);
    assert_eq!(skill_part("skchr_kroos_1", &[]).family, Family::Skill);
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
    let tables = MemberTables::open(&log, Path::new("data/gamedata")).unwrap();
    let m = Member {
        card: 1,
        character: "char_201_moeshd".into(),
        phase: 1,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let p = tables
        .convert(&log, &m, &tables.character_file, Conversion::default())
        .unwrap()
        .parameters;
    let prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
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
                && !matches!(
                    *name,
                    "DeckTalentToModifyRespawnMaxMultiplier"
                        | "TokenCardBuffConditionAvailableTalent"
                )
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
                for (field, fault) in &faults {
                    if *fault == crate::read::Fault::Unread {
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
                        || matches!(
                            name,
                            "DeckTalentToModifyRespawnMaxMultiplier"
                                | "TokenCardBuffConditionAvailableTalent"
                        )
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
                                let part = skill::behaviour(f, h, c, reader, &mut requests)?;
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
            for key in [
                "character/char_1045_svash2",
                "character/char_1052_kalts2",
                "character/char_4104_coldst",
                "character/char_4182_oblvns",
                "character/char_4199_makiri",
                "character/char_183_skgoat",
                "character/char_185_frncat",
                "enemy/enemy_10092_hlslp",
                "enemy/enemy_3005_lpeopl",
                "enemy/enemy_1093_ccsbr",
                "enemy/enemy_1245_ltseal",
                "enemy/enemy_1353_esabr",
                "enemy/enemy_9010_acpupp",
                "enemy/enemy_4015_musucr",
                "module/cetsyr_equip_1_2_p2",
                "module/cgbird_equip_2_2_p1",
                "module/f12yin_equip_2_2_p3",
                "module/gvial2_equip_3_3_p4",
                "skill/skchr_catap2_1",
                "skill/skchr_chen3_2",
                "skill/skchr_demetr_3",
                "skill/skchr_catap2_2",
                "skill/skchr_ccheal_1",
                "skill/skchr_ceylon_1",
                "skill/skchr_frncat_2",
                "skill/skchr_gnosis_1",
                "skill/skchr_hadiya_1",
                "skill/skchr_kalts2_3",
                "skill/skchr_laios_1",
                "skill/skchr_lemuen_3",
                "skill/skchr_marcil_3",
                "skill/skchr_mortis_2",
                "skill/skchr_phatom_2",
                "skill/skchr_provs_1",
                "skill/skchr_quercu_1",
                "skill/skchr_shwaz_1",
                "skill/skchr_swire2_1",
                "skill/skchr_threye_1",
                "skill/skchr_ulpia_3",
                "skill/skchr_wang_3",
                "skill/sktok_bqmleea",
                "skill/sktok_mhlbmb",
                "skill/sktok_spawnp",
                "skill/sktok_trpot_1",
                "skill/sktok_xb2obdg",
                "skill/skchr_angel2_1",
                "skill/skchr_aglna2_2",
                "skill/skchr_aglna2_3",
                "skill/skchr_lolxh_1",
                "skill/skchr_nothin_2",
                "skill/skchr_oxi_3",
                "skill/skchr_nearl2_2",
                "character/char_1014_nearl2",
                "character/char_4217_makoto",
                "token/token_10014_bstalk_crab",
                "token/trap_409_xbwood",
                "token/trap_494_xbasky",
            ] {
                Shipped::sample(key, &[], |file, value, h| scan(file, value, Some(h)));
            }
            Ok(())
        })
        .unwrap();
    let absent = [
        (
            "MarblesPhysicalTalent",
            "enemy_10111_ymgpck.json is exercised by physical_assignment_and_solid_policy_belong_to_one_enemy",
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

#[test]
fn b2_lpeopl_hud_plugin_name_has_no_battle_effect() {
    for changes in [&[][..], &[("_pluginName", Value::from(""))][..]] {
        record("enemy/enemy_3005_lpeopl", changes, |_, h| {
            let name = "LpeoplFearHudPluginTalent";
            let c = h
                .components
                .values()
                .find(|c| common::short(c.name) == name)
                .unwrap();
            let talent = modes::talent(h, c, &[], None).unwrap();
            let part = Faults::read(|f| TalentPrefab::read(f, h, &talent)).unwrap();
            assert_class(name, &part.class);
        });
    }
}

#[test]
fn a_makoto_buff_blackboard_hud_plugin_ignores_battle_fields() {
    record("character/char_4217_makoto", &[], |_, h| {
        let name = "BuffBlackboardStateHudPluginTalent";
        let c = h
            .components
            .values()
            .find(|c| common::short(c.name) == name)
            .unwrap();
        let talent = modes::talent(h, c, &[], None).unwrap();
        let part = Faults::read(|f| TalentPrefab::read(f, h, &talent)).unwrap();
        assert_class(name, &part.class);
    });
}

#[test]
fn a2_makiri_card_icon_with_num_plugin_talent_loads_cleanly() {
    let prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let graph = prefabs.graph(&Log::default(), "char_4199_makiri").unwrap();
    assert_eq!(graph.talents.len(), 3);
}
