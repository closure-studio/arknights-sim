//! One pinned load per registered reader. Only replace collaborators outside this export.
use super::super::{Seen, Type, hierarchy};
use super::*;
use crate::read::Log;
use crate::stage::{GameData, PrefabData};
use serde_json::json;
use std::path::Path;

// These script types do not occur in the offline schema. Use the same serialized
// field layouts as their exported siblings, not a second reader or a pre-built Rust part.
fn extra_scripts(p: &mut PrefabData) {
    let fields = |class: &str| p.schema[class].tree[3].clone();
    let mut damage = p.schema["Torappu.Battle.EmptyAbility"].tree.clone();
    let mut scale = p.schema["Torappu.Battle.Abilities.BuffAfterAffecting"]
        .tree
        .clone();
    let mut actions = fields("Torappu.Battle.Abilities.AnimatedActionToOwnerAbility")[40].clone();
    actions[1] = json!("_actions");
    let buffs = scale[3][4].clone();
    damage[3].as_array_mut().unwrap().extend([
        actions,
        buffs,
        json!(["UInt8", "_alwaysIncludeSelf", 0, []]),
    ]);
    let fields = scale[3].as_array_mut().unwrap();
    fields.truncate(4);
    fields.extend([
        json!(["float", "_defaultValue", 0, []]),
        json!(["UInt8", "_overwrite", 0, []]),
    ]);
    // sktok_beewax is not exported here. Its host scale behaviour has only the MonoBehaviour header.
    let mut host = scale.clone();
    host[3].as_array_mut().unwrap().truncate(4);
    for (name, tree) in [
        ("SetAtkScaleAsHostBasedFixed", host),
        ("TriggerWhenTakenDamageAbility", damage),
        ("UpdateAtkScaleByTraitData", scale),
    ] {
        let ty = format!("Torappu.Battle.Abilities.{name}");
        assert!(p.schema.insert(ty, Type { mono: true, tree }).is_none());
    }
    // Those of projectiles, in the layouts of char_4133_logos, skchr_logos_3, skchr_yu_3 and hbound_equip_1.
    let head = |class: &str| {
        let mut tree = p.schema[class].tree.clone();
        let fields = tree[3].as_array_mut().unwrap();
        let own = fields.iter().position(|field| field[1] == "_buffs");
        fields.truncate(own.unwrap_or(fields.len()));
        tree
    };
    let like = |class: &str, field: &str, name: &str| {
        let fields = p.schema[class].tree[3].as_array().unwrap();
        let mut own = fields.iter().find(|own| own[1] == field).unwrap().clone();
        own[1] = json!(name);
        own
    };
    let plain = |kind: &str, name: &str| json!([kind, name, 0, []]);
    let real_check = "Torappu.Battle.Abilities.AuraAbilityRealCheck";
    let after = "Torappu.Battle.Abilities.BuffAfterAffecting";
    let text = |name| like("Torappu.Battle.EmptyAbility", "_overrideSignalId", name);
    let words = "Torappu.Battle.Abilities.MultiRangedAttack";
    let mut added = Vec::new();
    for (name, like, own) in [
        (
            "Abilities.EliminateProjectileAbility",
            "Torappu.Battle.Abilities.EmptyAnimatedAbility",
            vec![],
        ),
        (
            "Abilities.ProjectileAuraAbility",
            real_check,
            vec![
                like(real_check, "_effects", "_effects"),
                like(real_check, "_targetValidator", "_projectileValidator"),
            ],
        ),
        (
            "Abilities.ProjectileMoveScaleBehaviour",
            after,
            vec![plain("float", "_moveScale")],
        ),
        (
            "Abilities.ProjectileProbElimateBehaviour",
            after,
            vec![
                plain("UInt8", "_eliminateOnEnter"),
                text("_effectOnEliminatePos"),
                text("_audioSignalWhenEliminate"),
            ],
        ),
        (
            "ProjectileValidator",
            after,
            vec![
                plain("int", "_targetSide"),
                plain("UInt8", "_verifyProjectileType"),
                plain("int", "_projectileType"),
                plain("UInt8", "_graphicExclude"),
                like(words, "_additionalProjectiles", "_projectileKeys"),
                plain("UInt8", "_onlySourceIsMe"),
            ],
        ),
    ] {
        let mut tree = head(like);
        tree[3].as_array_mut().unwrap().extend(own);
        added.push((format!("Torappu.Battle.{name}"), tree));
    }
    for (ty, tree) in added {
        assert!(p.schema.insert(ty, Type { mono: true, tree }).is_none());
    }
}

#[test]
fn shipped_component_readers() {
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    extra_scripts(&mut p);
    let data = GameData::open(Path::new("data")).unwrap();
    let raw =
        serde_json::from_slice(&std::fs::read("data/battle/buff_template_data.json").unwrap())
            .unwrap();
    let mut names: BTreeSet<_> = ABILITIES
        .iter()
        .map(|x| x.0)
        .chain(BEHAVIOURS.iter().map(|x| x.0))
        .chain(CHECKERS.iter().map(|x| x.0))
        .collect();
    let mut failures = Vec::new();
    for (name, key, id) in [
        (
            "AnimatedActionCastOnTileAbility",
            "enemy_1573_pyczog",
            -8224115691563363686,
        ),
        (
            "ProjectileToTileAbility",
            "enemy_1537_mhrors",
            -935584263901804391,
        ),
        (
            "SpawnTokenOnTileByIDAbility",
            "skchr_kazema_2",
            -5500881763622040931,
        ),
        ("Heal", "char_120_hibisc", -8250146253422869826),
        (
            "PassiveBuffAbility",
            "char_120_hibisc",
            -5678682346714250562,
        ),
        ("RangedAttack", "char_126_shotst", 2408647912278258540),
        ("MeleeAttack", "char_143_ghost", -4191513391056215697),
        ("AuraAbility", "char_201_moeshd", -6038215527418810552),
        ("RangedHeal", "char_226_hmau", 4315002402244877747),
        (
            "PassiveAttachmentAbility",
            "char_284_spot",
            -6735377907623944374,
        ),
        ("AbilityEventCounter", "char_363_toddi", 356072060765503566),
        ("EmptyAbility", "char_4016_kazema", 2737766979915450470),
        (
            "TriggerWhenTakenDamageAbility",
            "char_4016_kazema",
            2737766979915450470,
        ),
        (
            "AbilitySequenceGroup",
            "char_4016_kazema",
            -5388212664126502810,
        ),
        ("ActiveBuffAbility", "char_4016_kazema", 459317470513039462),
        (
            "AnimatedActionToOwnerAbility",
            "char_4016_kazema",
            -2305547045859915674,
        ),
        (
            "BuffAfterAffecting",
            "char_4016_kazema",
            -5354781700799494042,
        ),
        (
            "SetAtkScaleAsHostBasedFixed",
            "char_4016_kazema",
            -5354781700799494042,
        ),
        (
            "UpdateAtkScaleByTraitData",
            "char_4016_kazema",
            -5354781700799494042,
        ),
        (
            "AbilityParallelGroup",
            "char_464_cement",
            -1816065454453034000,
        ),
        (
            "ToggleablePassiveBuffAbility",
            "char_464_cement",
            2329956100050646000,
        ),
        (
            "BlockedToggleChecker",
            "char_464_cement",
            9037433966920397808,
        ),
        (
            "ThreePartChannelingAnimation",
            "enemy_10002_trtrsl",
            -4303995148391469397,
        ),
        (
            "AnimatedActionToTargetAbility",
            "enemy_10016_sggint",
            -8665823452478364904,
        ),
        ("BuffToOwner", "enemy_10023_vtsnky", -5242150380850898231),
        (
            "EmptyAnimatedAbility",
            "enemy_10025_vtmstr",
            -3714856342256237814,
        ),
        ("MultiMeleeAttack", "enemy_10027_vtsk", 8561928419525538706),
        ("MultiRangedAttack", "enemy_1586_suiy", -1739935168942716278),
        (
            "NoPreOneshotAnimation",
            "enemy_1010_demon",
            413111401963979532,
        ),
        (
            "BuffToOwnerDuringAbility",
            "enemy_10160_mnlaur",
            -1591560472890437991,
        ),
        (
            "AbilityRandomGroup",
            "enemy_1254_lypa",
            -4727514759071582951,
        ),
        (
            "GlobalAuraAbility",
            "enemy_1547_blord_2",
            -2688937077829896513,
        ),
        (
            "AbilityFirstSucceedGroup",
            "enemy_1361_dthrow",
            -776690748140041368,
        ),
        (
            "AbilitySelectableGroup",
            "enemy_1589_pppdth",
            -315499206445237134,
        ),
        (
            "AuraAbilityRealCheck",
            "enemy_10196_ubba",
            8672848280956713094,
        ),
        (
            "EliminateProjectileAbility",
            "enemy_10025_vtmstr",
            -3714856342256237814,
        ),
        (
            "ProjectileAuraAbility",
            "enemy_10196_ubba",
            8672848280956713094,
        ),
        (
            "ProjectileMoveScaleBehaviour",
            "char_4016_kazema",
            -5354781700799494042,
        ),
        (
            "ProjectileProbElimateBehaviour",
            "char_4016_kazema",
            -5354781700799494042,
        ),
    ] {
        assert!(names.remove(name), "{name}");
        let skill = key.starts_with("skchr_");
        let character = key.starts_with("char_") || skill;
        let dir = if skill {
            "skill"
        } else if character {
            "character"
        } else {
            "enemy"
        };
        let file = Path::new("prefab_data")
            .join(dir)
            .join(format!("{key}.json"));
        let mut record: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        match name {
            // Every pyczog tile action references the P6 ForceSetToTilePosition node.
            "AnimatedActionCastOnTileAbility" => {
                record
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r[0] == id)
                    .unwrap()[2][55][0] = json!("[]")
            }
            // No projectile_enemy_mhrors_fire_tile record in the local export.
            "ProjectileToTileAbility" => {
                record
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|r| r[0] == id)
                    .unwrap()[2][55] = json!("projectile_arrow")
            }
            "TriggerWhenTakenDamageAbility" => {
                record[60][1] = json!(format!("Torappu.Battle.Abilities.{name}"));
                record[60][2].as_array_mut().unwrap().extend([
                    json!(["[]", []]),
                    json!([]),
                    json!(1),
                ]);
            }
            "SetAtkScaleAsHostBasedFixed" => {
                record[78][1] = json!(format!("Torappu.Battle.Abilities.{name}"));
                record[78][2].as_array_mut().unwrap().truncate(4);
            }
            "UpdateAtkScaleByTraitData" => {
                record[78][1] = json!(format!("Torappu.Battle.Abilities.{name}"));
                record[78][2][4] = json!("3f4ccccd");
                record[78][2][5] = json!(0);
            }
            // A projectile that is not exported; P6 selector, BuffTrigger and IfConditions in the grant.
            "MultiRangedAttack" => record[27][2][47] = json!("projectile_arrow"),
            "AbilityFirstSucceedGroup" => {
                for child in [51, 60] {
                    record[child][2][4] = json!([0, 0]);
                    record[child][2][47] = json!("projectile_arrow");
                    record[child][2][57] = json!(0);
                }
            }
            "AbilitySelectableGroup" => {
                for slot in record[36][2][16].as_array_mut().unwrap() {
                    slot[0] = json!([0, 7409896551109491826_i64]);
                    slot[1] = json!([0, 0]);
                }
            }
            "AuraAbilityRealCheck" => {
                record[73][2][11] = json!([]);
                record[73][2][12] = json!([]);
                record[76][1] = json!("Torappu.Battle.TargetValidator");
                record[76][2].as_array_mut().unwrap().truncate(5);
            }
            "EliminateProjectileAbility" => {
                record[68][1] = json!(format!("Torappu.Battle.Abilities.{name}"));
            }
            "ProjectileAuraAbility" => {
                record[73][1] = json!(format!("Torappu.Battle.Abilities.{name}"));
                let own = record[73][2].as_array_mut().unwrap();
                own.truncate(11);
                own.extend([json!([]), json!([0, 8314211628653361286_i64])]);
                record[76][1] = json!("Torappu.Battle.ProjectileValidator");
                let own = record[76][2].as_array_mut().unwrap();
                own.truncate(4);
                own.extend([1, 1, 1, 1].map(|value| json!(value)));
                own.extend([json!([]), json!(0)]);
            }
            "ProjectileMoveScaleBehaviour" | "ProjectileProbElimateBehaviour" => {
                record[78][1] = json!(format!("Torappu.Battle.Abilities.{name}"));
                let own = record[78][2].as_array_mut().unwrap();
                own.truncate(4);
                own.extend(match name {
                    "ProjectileMoveScaleBehaviour" => vec![json!("3f800000")],
                    _ => vec![json!(1), json!("yu_skill3_annex_01"), json!("yu_elimated")],
                });
            }
            _ => {}
        }
        let seen = Seen::default();
        let h = hierarchy(&file, &record, &p.schema, &seen).unwrap();
        let index = h.ids[&id];
        let c = &h.components[&index];
        assert_eq!(class(c), Some(name));
        let result = Log::load(|log| {
            let mut templates = Templates::new(
                crate::parts::NODES,
                &raw,
                (&data.buffs, &data.breaks),
                (&data.root, &p),
            );
            let mut src = Sources {
                hierarchy: &h,
                character,
                searches: &mut Searches::default(),
                prefabs: &p,
                board: &Blackboard::default(),
                user: User {
                    log,
                    file: &file,
                    path: name,
                },
                templates: Some(&mut templates),
                clips: None,
            };
            let mut graph = Components::default();
            Faults::read(|f| {
                if find(ABILITIES, name).is_some() {
                    let key = graph.read(f, &mut src, index)?;
                    if matches!(
                        name,
                        "AnimatedActionCastOnTileAbility"
                            | "ProjectileToTileAbility"
                            | "SpawnTokenOnTileByIDAbility"
                    ) {
                        assert!(graph.specs[key.0].class.targets_tiles(), "{name}");
                    }
                } else {
                    let mut row = Row {
                        c,
                        f,
                        sources: &mut src,
                        graph: &mut graph,
                        children: Vec::new(),
                        passive: Arc::default(),
                        range: None,
                    };
                    if let Some(read) = find(BEHAVIOURS, name) {
                        let behaviour = read(&mut row)?;
                        if name == "SetAtkScaleAsHostBasedFixed" {
                            assert_eq!(format!("{behaviour:?}"), "HostAttack");
                        }
                    } else {
                        find(CHECKERS, name).unwrap()(&mut row)?;
                    }
                    c.data.close(f);
                }
                Ok(())
            })
            .map_err(|why| log.broken(&file, name, &why))
        });
        if let Err(e) = result {
            failures.push(format!("{name}: {e}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(names.is_empty(), "missing fixtures: {names:?}");
}

// The sole exported component is enemy-to-enemy. The original must identify its T12 dependency;
// toggle the two side fields in memory to load the character version through the same reader.
#[test]
fn t11_link_validator_distinguishes_enemy_and_operator_links() {
    let p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let file = Path::new("prefab_data/enemy/enemy_1369_bmbcar1.json");
    let mut record: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let id = 913067385264314644_i64;
    for enemy in [true, false] {
        if !enemy {
            let row = record
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| r[0] == id)
                .unwrap();
            row[2][5] = json!(0);
            row[2][6] = json!(0);
        }
        let seen = Seen::default();
        let h = hierarchy(file, &record, &p.schema, &seen).unwrap();
        let v = &h.components[&h.ids[&id]];
        let path = "TokenOrHostTargetValidator";
        assert_eq!(super::super::common::short(v.name), path);
        let loaded = Log::load(|log| {
            Faults::read(|f| read_validator(f, &h, v, User { log, file, path }, &mut vec![]))
                .map_err(|why| log.broken(file, path, &why))
        });
        if enemy {
            assert!(
                loaded
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("enemy host linkage (T12)")
            );
        } else {
            assert_eq!(format!("{:?}", loaded.unwrap().class), "Related(false)");
        }
    }
}
