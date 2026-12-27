//! What comes out of whole prefabs as they are shipped, `tests/prefab_data`, by the readers that a stage uses. One
//! part that nobody builds and nobody calls a mere show fails here.
use super::ability::{Components, Sources};
use super::common::short;
use super::projectile::Launcher;
use super::*;
use crate::engine::{Blackboard, BlackboardValue, Buff};
use crate::entity::{AbilitySpec, BuffData, ProjectileData, Searches};
use crate::parts::buff::Request;
use crate::parts::node::{Templates, User};
use crate::parts::{NODES, PROJECTILE_PARTS, PROJECTILES};
use crate::read::{Failure, LoadError};
use crate::stage::{GameData, collect};
use serde_json::json;
use std::collections::BTreeSet;

pub(crate) fn prohibit(p: &PrefabData) -> crate::parts::ability::passive::Prohibit {
    let file = Path::new("prefab_data/enemy/enemy_8017_vcblva.json");
    let record = p.enemy_record("enemy_8017_vcblva").unwrap();
    Log::load(|log| {
        p.with_hierarchy(log, record, |h| {
            let c = h
                .components
                .values()
                .find(|c| short(c.name) == "ProhibitBuildInRangeAbility")
                .unwrap();
            assert!(super::ability::registered(c.name));
            Faults::read(|f| crate::parts::ability::read::prohibit_tiles(&mut Raw(f, &c.data)))
                .map_err(|why| log.broken(file, "", &why))
        })
    })
    .unwrap()
}
pub(crate) fn season(p: &PrefabData) -> Arc<dyn crate::parts::tile::TileClass> {
    let file = Path::new("prefab_data/tile/tile_puddle.json");
    Log::load(|log| {
        p.with_hierarchy(log, p.tile_record("tile_puddle").unwrap(), |h| {
            let c = h
                .components
                .values()
                .find(|c| short(c.name) == "SandboxSeasonCheckerWithBlackboard")
                .unwrap();
            let read = crate::parts::find(crate::parts::tile::BEHAVIOURS, c.name).unwrap();
            Faults::read(|f| {
                let part = read(&mut Raw(f, &c.data))?;
                c.data.close(f);
                Ok(part)
            })
            .map_err(|why| log.broken(file, "", &why))
        })
    })
    .unwrap()
}

// Keep the constructed level components outside the export and its checksummed manifest.
pub(crate) static LEVEL_INPUTS: std::sync::LazyLock<PrefabData> = std::sync::LazyLock::new(|| {
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    p.manifest = "tests/level_inputs/manifest.json".into();
    p
});
#[test]
fn wiring_missing_device_uses_the_token_record_reader_before_placement() {
    use crate::stage::{preset::Presets, rune::Rules};
    let mut p = PrefabData::open(Path::new("tests/prefab_data")).unwrap();
    let file = Path::new("data/levels/obt/main/level_main_05-09.json");
    let load = |p: &PrefabData| {
        Log::load(|log| {
            let v = log.json(file)?;
            let mut row = Field::root(log, file, &v).object()?;
            Presets::read(&mut row, &Rules::default(), p)
        })
    };
    let key = "trap_007_ballis";
    assert!(load(&p).err().unwrap().to_string().contains(key));
    // Use one existing device record under the missing key. This is not a ballista skill or skin.
    let schema = std::mem::take(&mut p.schema);
    let token = Path::new("tests/prefab_data/token/trap_001_crate.json");
    Log::load(|log| {
        p.record(
            (
                "token",
                RecordKind::Prefab(AssetKind::Character),
                key,
                None,
                Field::root(log, token, &json!("7853c5ff5cd5628b")),
            ),
            token.into(),
            &schema,
            &mut Spines::default(),
        )
    })
    .unwrap();
    p.schema = schema;
    let placed = load(&p).unwrap().placed;
    assert_eq!(placed.len(), 4);
    let first = &placed[0];
    assert_eq!(
        (first.alias.as_str(), first.member.level, first.member.skill),
        (key, 6, 0)
    );
    assert_eq!(
        first.placed.as_ref().unwrap().tile,
        crate::stage::GridPosition { row: 2, col: 7 }
    );
}

pub(crate) fn late_opera() -> Vec<crate::stage::story::Opera> {
    use crate::stage::{effects::Effects, story::read_opera};
    let file = Path::new("operaConfig");
    let data = GameData::open(Path::new("data")).unwrap();
    Log::load(|log| {
        read_opera(
            &data,
            &LEVEL_INPUTS,
            Field::root(log, file, &json!("late")),
            &mut Effects::default(),
        )
    })
    .unwrap()
}

pub(crate) struct Shipped {
    prefabs: PrefabData,
    data: GameData,
}
/// An ability with those below it, the last one, and what its selectors and ranges are.
pub(crate) struct ShippedAbility {
    pub specs: Vec<AbilitySpec>,
    pub searches: Searches,
}

impl Shipped {
    fn record(&self, key: &str) -> &str {
        self.prefabs
            .asset_record(AssetKind::Projectile, key)
            .unwrap()
    }
    pub(crate) fn open() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        Self {
            prefabs: PrefabData::open(&root.join("tests/prefab_data")).unwrap(),
            data: GameData::open(&root.join("data")).unwrap(),
        }
    }
    /// Visit raw components before unit admission, including token and dynamic records in a full export.
    pub(super) fn scan(
        dir: &Path,
        key: Option<&str>,
        changes: &[(&str, Value)],
        mut visit: impl FnMut(&Path, &Value, &Hierarchy<'_>),
    ) {
        let selected = key.map(|key| dir.join(format!("{key}.json")));
        Log::load(|log| {
            let manifest = dir.join("manifest.json");
            let value = log.json(&manifest)?;
            let root = Field::root(log, &manifest, &value);
            let component = |kind: &str| {
                let whole = matches!(
                    kind,
                    "character" | "enemy" | "module" | "skill" | "token" | "dynamic" | "projectile"
                );
                // Beside the one that is asked for there may be records of any kind.
                (whole || selected.is_some()).then_some(())
            };
            PrefabData::records(
                dir,
                root,
                &mut Spines::default(),
                component,
                |entry, file, schema, _| {
                    if selected.as_ref().is_some_and(|own| *own != file) {
                        return Ok(());
                    }
                    let (_, mut record) = checked(log, &file, entry.4)?;
                    for (field, value) in changes {
                        set_field(
                            schema,
                            record.as_array_mut().unwrap(),
                            None,
                            field,
                            value.clone(),
                        );
                    }
                    let seen = Seen::default();
                    let h =
                        hierarchy(&file, &record, schema, &seen).map_err(|why| log.report(why))?;
                    visit(&file, &record, &h);
                    Ok(())
                },
            )?;
            Ok(())
        })
        .unwrap();
    }

    pub(super) fn buff_templates(&self) -> PathBuf {
        self.data.root.join("battle/buff_template_data.json")
    }

    /// The record of an asset, or of a module, whatever `kind` is then.
    fn text(&self, kind: AssetKind, key: &str) -> &str {
        let module = self.prefabs.module_records.get(key).map(String::as_str);
        module
            .or_else(|| self.prefabs.asset_record(kind, key))
            .unwrap()
    }
    /// Its record, after this `change`. Each object is `[id, class, fields]`.
    fn change(&mut self, kind: AssetKind, key: &str, change: impl FnOnce(&Self, &mut Vec<Value>)) {
        let mut record: Vec<Value> = serde_json::from_str(self.text(kind, key)).unwrap();
        change(self, &mut record);
        let text = serde_json::to_string(&record).unwrap();
        match self.prefabs.module_records.get_mut(key) {
            Some(own) => *own = text,
            None => drop(self.prefabs.assets.insert((kind, key.into()), text)),
        }
    }
    /// The `field` of the first component `class` has this value.
    pub(crate) fn set(
        &mut self,
        kind: AssetKind,
        key: &str,
        (class, field): (&str, &str),
        value: Value,
    ) {
        self.change(kind, key, |own, record| {
            set_field(&own.prefabs.schema, record, Some(class), field, value);
        });
    }
    /// Without the component `class`.
    pub(crate) fn drop(&mut self, kind: AssetKind, key: &str, class: &str) {
        self.change(kind, key, |_, record| {
            let is = |own: &Value| short(own[1].as_str().unwrap()) == class;
            let at = record.iter().position(is).unwrap();
            let id = record.remove(at)[0].clone();
            for object in record.iter_mut().filter(|own| own[1] == "GameObject") {
                let pairs = object[2][0].as_array_mut().unwrap();
                pairs.retain(|pair| pair[0][1] != id);
            }
        });
    }
    // 29F0E18: no additional serialized fields beyond SimpleProjectile.
    pub(crate) fn extra_projectile(&mut self) -> Arc<ProjectileData> {
        let key = "projectile_crossbow";
        let old = "Torappu.Battle.SimpleProjectile";
        let new = "Torappu.Battle.Thorn2ExtraProjectile";
        let schema = self.prefabs.schema.remove(old).unwrap();
        self.prefabs.schema.insert(new.into(), schema);
        self.change(SHOT, key, |_, record| {
            record.iter_mut().find(|r| r[1] == old).unwrap()[1] = json!(new)
        });
        self.projectile(key).unwrap()
    }
    /// Reads as a member does whose board names the projectile `key`.
    pub(crate) fn projectile(
        &self,
        key: &str,
    ) -> std::result::Result<Arc<ProjectileData>, LoadError> {
        let mut named = Blackboard::default();
        named.put("projectile", BlackboardValue::String(key.into()));
        self.reads(&[], &named, |f, user, templates| {
            let by = Launcher {
                board: &Blackboard::default(),
                user,
                templates: Some(templates),
                within: None,
            };
            self.prefabs.projectile(f, key, by)
        })
    }
    /// The ability `class` of a prefab.
    pub(crate) fn ability(
        &self,
        kind: AssetKind,
        key: &str,
        class: &str,
    ) -> std::result::Result<ShippedAbility, LoadError> {
        let text = self.text(kind, key);
        let board = Blackboard::default();
        self.reads(&[text], &board, |f, user, templates| {
            self.prefabs.with_hierarchy(user.log, text, |h| {
                let mut searches = Searches::default();
                let mut src = Sources {
                    hierarchy: h,
                    searches: &mut searches,
                    prefabs: &self.prefabs,
                    board: &board,
                    user,
                    templates: Some(templates),
                    clips: None,
                    skill: None,
                };
                let mut own = h.components.iter().filter(|(_, c)| short(c.name) == class);
                let (&index, _) = own.next().unwrap_or_else(|| panic!("{key} {class}"));
                let mut graph = Components::default();
                graph.read(f, &mut src, index)?;
                let specs = graph.specs;
                Ok(ShippedAbility { specs, searches })
            })
        })
    }
    pub(super) fn reads<T>(
        &self,
        launchers: &[&str],
        board: &Blackboard,
        read: impl FnOnce(&Faults<'_>, User<'_>, &mut Templates<'_>) -> Checked<T>,
    ) -> std::result::Result<T, LoadError> {
        self.reads_with(Vec::new(), launchers, board, read)
    }
    fn reads_with<T>(
        &self,
        mut requests: Vec<Request>,
        launchers: &[&str],
        board: &Blackboard,
        read: impl FnOnce(&Faults<'_>, User<'_>, &mut Templates<'_>) -> Checked<T>,
    ) -> std::result::Result<T, LoadError> {
        Log::load(|log| {
            let (data, prefabs) = (&self.data, &self.prefabs);
            let own = launchers.iter().map(|text| prefabs.named(text));
            own.for_each(|record| asked(&record, &mut requests));
            let launchers = launchers.iter().copied();
            let boards = std::iter::once(board);
            let raw = collect::templates(log, data, requests.iter(), prefabs, launchers, boards)?;
            let tables = (&data.buffs, &data.breaks);
            let mut templates = Templates::new(NODES, &raw, tables, (&data.root, prefabs));
            let file = Path::new("shipped");
            let user = User {
                log,
                file,
                path: "",
            };
            Faults::read(|f| read(f, user, &mut templates))
                .map_err(|why| log.broken(file, "", &why))
        })
    }
}

pub(super) fn set_field(
    schema: &BTreeMap<String, Type>,
    record: &mut [Value],
    class: Option<&str>,
    field: &str,
    value: Value,
) {
    let slot = record.iter_mut().find_map(|part| {
        let name = part[1].as_str().unwrap();
        if class.is_some_and(|class| short(name) != class) {
            return None;
        }
        let fields = schema[name].tree[3].as_array().unwrap();
        let i = fields.iter().position(|f| f[1] == field)?;
        Some(&mut part[2][i])
    });
    *slot.unwrap_or_else(|| panic!("{class:?} {field}")) = value;
}

/// The buffs in the lists of an ability, which a squad asks for by what it has read of them.
fn asked(value: &Value, found: &mut Vec<Request>) {
    match value {
        Value::Object(members) => {
            let text = |name: &str| members.get(name).and_then(Value::as_str);
            let own = match members.get("loadFromDB") {
                Some(on) if *on == 1 => text("buffKey").map(|key| Request::Entry {
                    key: key.into(),
                    board: Blackboard::default(),
                    place: |_, _| {},
                }),
                Some(_) => text("templateKey").map(wanted),
                None => None,
            };
            found.extend(own);
            members.values().for_each(|value| asked(value, found));
        }
        Value::Array(values) => values.iter().for_each(|value| asked(value, found)),
        _ => {}
    }
}

fn wanted(template: &str) -> Request {
    let own = Buff {
        key: String::new(),
        lifetime: None,
        modifiers: Vec::new(),
        flags: Vec::new(),
    };
    Request::Own(Arc::new(BuffData {
        template: Some(template.into()),
        ..own.into()
    }))
}

/// The type of a part, with its kind if it has one.
fn built(part: &dyn std::fmt::Debug) -> String {
    let text = format!("{part:#?}");
    let word = |text: &str| {
        let end = text.find(|c: char| !c.is_alphanumeric());
        text[..end.unwrap_or(text.len())].to_owned()
    };
    let kind = text
        .lines()
        .find_map(|line| line.strip_prefix("    kind: "));
    let kind = kind.map(word).filter(|kind| kind != "Limited");
    match kind {
        Some(kind) => format!("{}/{kind}", word(&text)),
        None => word(&text),
    }
}
/// Components absent from both exported schemas are exercised in card_tests and deck_tests.
pub(super) const NO_CARD_RECORD: &[(&str, &str)] = &[
    ("Thorn2CardTalent", "not exported: char_1039_thorn2"),
    ("PropLikeTrap", "not exported: token root"),
    ("SandboxV3ResTrap", "not exported: token root"),
    (
        "DeckTalentToModifyRespawnMaxMultiplier",
        "not exported: character or module talent",
    ),
    (
        "DeckTakeExtraEnemyTalent",
        "not exported: character or module talent",
    ),
    (
        "TokenCardBuffConditionAvailableTalent",
        "not exported: token talent",
    ),
    ("CharacterCard", "not exported: constructed by Deck"),
    ("TokenCard", "not exported: constructed by Deck"),
    (
        "RuntimeCostModifier",
        "not exported: created from a card buff board",
    ),
    (
        "RuntimeRespawnTimeModifier",
        "not exported: created from a card buff board",
    ),
    (
        "RemainingRespawnTimeModifier",
        "not exported: created from a card buff board",
    ),
    (
        "MiscSettingModifier",
        "not exported: created from a card buff board",
    ),
];
/// These are nested in BuildCondition.SerializedState, not components in the schema.
pub(super) const BUILD_GATES: &[(&str, &str)] = &[
    ("FilterByTileOption", "token/trap_494_xbasky"),
    (
        "FilterByTileEnemy",
        "not exported: inline token build condition",
    ),
    (
        "FilterByTileBlackboard",
        "not exported: inline token build condition",
    ),
    (
        "OverlapCharacterCondition",
        "not exported: inline token build condition",
    ),
    (
        "CloseToAdvancedMaskTile",
        "not exported: inline token build condition",
    ),
    (
        "MlyssWtrmanCondition",
        "not exported: inline token build condition",
    ),
    (
        "Kalts2TokenBuildCondition",
        "not exported: inline token build condition",
    ),
];
pub(super) const CARD_TALENTS: &[(&str, &str, &str)] = &[
    (
        "DeckTalentToAddMaxCost",
        "character/char_102_texas",
        "kind: Initial",
    ),
    (
        "DeckTalentToAddCardCost",
        "module/headbr_equip_1_2_p2",
        "kind: Cost",
    ),
    (
        "DeckTalentToAddMinCostWithBuff",
        "character/char_4228_closur",
        "kind: Minimum",
    ),
    (
        "DeckTalentToModifyHealScaleByCost",
        "character/char_298_susuro",
        "kind: Heal",
    ),
    (
        "DeckBuffTalent",
        "module/amgoat_equip_1_2_p2",
        "kind: Buffs",
    ),
    (
        "DecklikeRuntimeCostTalent",
        "module/chiave_equip_1_1_p1",
        "kind: Runtime",
    ),
    ("DeckMiscTalent", "module/doberm_equip_1_1_p1", "kind: Misc"),
    (
        "PeriodModifySharedDataBbTalent",
        "character/char_4141_marcil",
        "Period {",
    ),
];
pub(super) const CARD_QUERIES: &[(&str, &str, &str)] = &[
    (
        "TokenOrAdvancedSelector",
        "character/char_003_kalts",
        "Merge {",
    ),
    ("TokenOrHostSelector", "skill/skchr_ling_2", "Related {"),
    (
        "AdvancedSelectorTokenOrHost",
        "skill/skchr_morphs_1",
        "Related {",
    ),
    (
        "AllyBlockedAdvancedSelector",
        "skill/skchr_morphs_1",
        "Allies {",
    ),
    (
        "BlockedTargetAdvancedSelector",
        "character/char_297_hamoni",
        "Blocked {",
    ),
    (
        "AdvancedSelectorWithHostOrTokenRange",
        "skill/skchr_ray_1",
        "Borrowed {",
    ),
    (
        "Kalts2S3TransportCharacterSelector",
        "character/char_1052_kalts2",
        "Transport {",
    ),
    (
        "OriginCostTargetValidator",
        "character/char_237_gravel",
        "Cost(",
    ),
    (
        "InTokenAttackRangeValidator",
        "skill/skchr_closur_2",
        "InToken",
    ),
    (
        "DemetrGridPositionRange",
        "skill/skchr_demetr_3",
        "Demetr {",
    ),
    (
        "SingleIdTargetValidator",
        "skill/skchr_aphris_2",
        "SingleId",
    ),
    ("AphrisRange", "skill/skchr_aphris_2", "Aphris {"),
    ("CastTokenSkill", "skill/skchr_doroth_1", "Token"),
];
pub(super) const DEVICE_ROOTS: &[(&str, &str)] = &[
    ("Token", "token/token_10002_kalts_mon3tr"),
    ("Trap", "token/token_10000_silent_healrb"),
    ("MapDependentTrap", "token/trap_001_crate"),
    ("BossHudTrap", "token/trap_058_gunctrl"),
    ("GiantTrap", "token/trap_444_xbexbi"),
    ("RallyPoint", "token/token_10014_bstalk_crab"),
    (
        "PropLikeStaticBlockToken",
        "token/token_10055_phatm2_mndclv",
    ),
    ("SandboxResTrap", "token/trap_409_xbwood"),
];
/// What each entry of the two tables becomes.
const BUILT: [(&str, &str); 23] = [
    ("BounceProjectile", "Bounce"),
    ("LassoProjectile", "Lasso"),
    ("SimpleProjectile", "Simple"),
    ("AdvancedMovement", "Movement/Advanced"),
    ("AttachToTarget", "Movement/AttachTo"),
    ("AuraHitBehaviour", "AuraHit"),
    ("SourceRangeSnapshotBehaviour", "Snapshot"),
    ("RespawnProjectileAuraBehaviour", "Respawn"),
    ("BounceHitBehaviour", "Selected/Bounce"),
    ("BouncedAdvancedMovement", "Movement/Bounced"),
    ("EffectBehaviour", "Shown"),
    ("HarpoonRenderer", "Shown"),
    ("HitBehaviour", "Hits/Plain"),
    ("MultiHitBehaviour", "Hits/Multi"),
    ("ParacurveMovement", "Movement/Paracurve"),
    ("PositionBasedLineRenderer", "Shown"),
    ("ProjectileActionBehaviour", "Adds"),
    ("ScaleableHitBehaviour", "Hits/Scaled"),
    ("ScatteredProjectileHitBehaviour", "Selected/Scattered"),
    ("SelectorHitBehaviour", "Selected/Plain"),
    ("SequenceEffectBehaviour", "Shown"),
    ("TileSelectorHitBehaviour", "Selected/Tiles"),
    ("TriggerAudioSignalBehaviour", "Shown"),
];

/// What the classes of P6 leave out of these: parts, nodes and selectors.
const LATER: [(&str, &[&str]); 18] = [
    ("projectile_chr_dminon_dead", &["CacheAtkToBBBehaviour"]),
    (
        "projectile_chr_aglna2_s3_aura",
        &["StopOnSourceSkillInactiveBehaviour"],
    ),
    ("projectile_amgoat_s2", &["AdvancedApplyDamage"]),
    ("projectile_chr_chen2_s2", &["SelectorForceHitBehaviour"]),
    ("projectile_chr_ines_guard_back", &["AdvancedApplyDamage"]),
    ("projectile_chr_lemuen_s2", &["FixedValueDamage"]),
    ("projectile_chr_lemuen_s3", &["RootTileSelector"]),
    (
        "projectile_chr_rosmon_s1",
        &["AdvancedApplyDamage", "IsBlackboardZero"],
    ),
    (
        "projectile_chr_veen_s3",
        &[
            "AssignAttributeToBB",
            "CalculateBlackboardValueViaParams",
            "FilterByBlackboardValue",
            "FixedValueDamage",
        ],
    ),
    (
        "projectile_chr_whitw2_funnel_s1_1",
        &["Whitw2S1HitBehaviour"],
    ),
    (
        "projectile_chr_yukari_s1_final",
        &[
            "AdvancedApplyDamage",
            "CheckUnitAlive",
            "CreateBuffAllowAll",
        ],
    ),
    (
        "projectile_enemy_bdguad",
        &["BoomerHitBehaviour", "FarthestPointMovement"],
    ),
    ("projectile_enemy_bolicp", &["FarthestPointMovement"]),
    ("projectile_enemy_bolicp_2", &["FarthestPointMovement"]),
    (
        "projectile_enemy_sfsui_s3_ray",
        &["HarpoonMovement", "LaserHitBehaviour"],
    ),
    ("projectile_enemy_shchmr_fire", &["AdvancedApplyDamage"]),
    (
        "projectile_enemy_shchmr_fire_damage",
        &["AdvancedApplyDamage"],
    ),
    ("projectile_portlexi", &["FixedValueDamage"]),
];

/// No shipped projectile pulls anybody: see [`the_two_that_pull_are_read_with_the_fields_of_a_link`].
const PULLS: [&str; 2] = ["NetCatcherProjectile", "PullHitTargetBehaviour"];
const SHOT: AssetKind = AssetKind::Projectile;
/// Its lists are empty, for the nodes of P6.
pub(crate) fn silence(own: &mut Shipped, key: &str) {
    own.change(SHOT, key, |own, record| {
        let class = "Torappu.Battle.Projectiles.ProjectileActionBehaviour";
        let fields = own.prefabs.schema[class].tree[3].as_array().unwrap();
        let at = fields.iter().position(|field| field[1] == "_actions");
        for part in record.iter_mut().filter(|part| part[1] == class) {
            part[2][at.unwrap()] = json!(["[]", []]);
        }
    });
}

/// 2735E20: a level is the place from the zero index on in whatever the table says.
#[test]
fn a_force_is_what_the_constants_of_the_battle_say() {
    let own = Shipped::open();
    let root = std::env::temp_dir().join(format!("arknights-sim-forces-{}", std::process::id()));
    std::fs::create_dir_all(root.join("excel")).unwrap();
    let table = json!({"pushForces": [1., 7.5], "pushForceZeroIndex": 1});
    std::fs::write(root.join("excel/gamedata_const.json"), table.to_string()).unwrap();
    let forces = Log::load(|log| {
        let tables = (&own.data.buffs, &own.data.breaks);
        let raw = BTreeMap::new();
        let templates = Templates::new(NODES, &raw, tables, (&root, &own.prefabs));
        templates.forces(log, "pushForces", "pushForceZeroIndex")
    });
    std::fs::remove_dir_all(&root).unwrap();
    let forces = forces.unwrap();
    assert_eq!(
        [-2, -1, 0, 4].map(|level| forces.at(level)),
        [1., 1., 7.5, 7.5]
    );
}

/// No export has their layout, so they get that of a link with their own fields after it.
#[test]
fn the_two_that_pull_are_read_with_the_fields_of_a_link() {
    let key = "projectile_enemy_dmech_charge";
    let mut own = Shipped::open();
    let whole = |name: &str| format!("Torappu.Battle.{name}");
    let add = |own: &mut Shipped, from: &str, to: &str, at, fields: &[(&str, &str, Value)]| {
        let mut tree = own.prefabs.schema[from].tree.clone();
        let list = tree[3].as_array_mut().unwrap();
        list.truncate(at);
        let more = fields.iter().map(|(kind, name, _)| match *kind {
            // As any text of the export has it.
            "string" => {
                let text = own.prefabs.schema[from].tree[3].as_array().unwrap();
                let mut text = text.iter().find(|own| own[0] == "string").unwrap().clone();
                text[1] = json!(name);
                text
            }
            kind => json!([kind, name, 0, []]),
        });
        list.extend(more);
        own.prefabs
            .schema
            .insert(to.into(), Type { mono: true, tree });
    };
    let real = |v: f32| json!(format!("{:08x}", v.to_bits()));
    let net = [
        ("string", "_blackboardPrefix", json!("pull")),
        ("int", "_pullForceLevel", json!(2)),
        ("float", "_firstPartTime", real(0.5)),
        ("UInt8", "_stopAfterFirstPulledBack", json!(0)),
        ("float", "_secondPartTime", real(1.5)),
        ("UInt8", "_stopAfterSecondPulledBack", json!(1)),
        ("UInt8", "_allowInputTargetDead", json!(1)),
        ("float", "_secondPullSourceOffset", real(0.75)),
        ("float", "_maxRandomOffset", real(0.25)),
    ];
    let lasso = whole("LassoProjectile");
    // Without the last field, which only a lasso has.
    let end = own.prefabs.schema[&lasso].tree[3].as_array().unwrap().len() - 1;
    add(&mut own, &lasso, &whole(PULLS[0]), end, &net);
    let pulls = [
        ("float", "_pullSourceOffset", real(0.5)),
        ("float", "_pullDuration", real(3.)),
    ];
    let empty = whole("EmptyAbility");
    let part = whole(&format!("Projectiles.{}", PULLS[1]));
    add(&mut own, &empty, &part, 4, &pulls);
    own.change(SHOT, key, |_, record| {
        let at = record.iter().position(|part| part[1] == lasso).unwrap();
        record[at][1] = json!(whole(PULLS[0]));
        let own = record[at][2].as_array_mut().unwrap();
        own.truncate(end);
        own.extend(net.iter().map(|field| field.2.clone()));
        let (object, id) = (record[at][2][0].clone(), 1);
        let mut fields = vec![object.clone(), json!(1), json!([0, 0]), json!("")];
        fields.extend(pulls.iter().map(|field| field.2.clone()));
        record.push(json!([id, part, fields]));
        let holder = record.iter_mut().find(|part| part[0] == object[1]).unwrap();
        holder[2][0].as_array_mut().unwrap().push(json!([[0, id]]));
    });
    let data = own.projectile(key).unwrap();
    // `pullForces` and `pullForceZeroIndex` of gamedata_const.json.
    let forces = "forces: Forces { levels: [0.0, 2.0, 10.0, 40.0, 42.0, 44.0, 46.0], zero: 3 }";
    let text = format!("{:?}", data.class);
    let parts = "level: 2, parts: [Part { time: 0.5, ends: false }, Part { time: 1.5, ends: true }], \
        keeps_place: true, offset: 0.75, most_random: 0.25";
    for expected in ["prefix: \"pull\"", "duration: 20.0", parts, forces] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    let text = format!("{:?}", data.parts);
    let part = format!("PullsTarget {{ offset: 0.5, duration: 3.0, {forces} }}");
    assert!(text.contains(&part), "{text}");
}

pub(crate) fn pope_reborn(
    data: &GameData,
    prefabs: &PrefabData,
    spec: &mut crate::entity::TalentSpec,
) {
    let key = "enemy_1567_pope";
    let log = Log::default();
    let row = data.enemy_parameters(&log, key, 0).unwrap();
    let graph = prefabs.graph(&log, key).unwrap();
    let i = graph
        .talents
        .iter()
        .position(|t| t.path_id == -6622644450375700137)
        .unwrap();
    spec.class = prefabs.talents(key)[i].as_ref().unwrap().class.clone();
    spec.raw = row
        .parameters
        .talent
        .blackboard
        .talent(&graph.talents[i].key)
        .into();
}

pub(crate) fn faust_branch_trigger(searches: &mut Searches) -> crate::entity::TriggerId {
    shipped_trigger("enemy/enemy_1508_faust", 1557583414780387690, searches)
}
pub(crate) fn shipped_trigger(
    key: &str,
    path: i64,
    searches: &mut Searches,
) -> crate::entity::TriggerId {
    let mut read = None;
    Shipped::scan(Path::new("prefab_data"), Some(key), &[], |_, _, h| {
        let trigger = Faults::read(|f| super::search::any_trigger(f, h, path)).unwrap();
        read = Some(trigger.set_up(searches));
    });
    read.unwrap()
}

/// Every component on the root is in the list, in its order, and every entry of the two tables is among them.
#[test]
fn every_class_and_part_of_a_projectile_comes_out_of_a_shipped_prefab() {
    let entries = PROJECTILES.iter().map(|(name, _)| *name);
    let parts = PROJECTILE_PARTS.iter().map(|(name, _)| *name);
    // No enemy projectile in this small export. The shipped crgun component is read separately.
    // No corresponding CAB/schema in this export. Adding one must promote the row to BUILT.
    let unavailable = [
        "Thorn2ExtraProjectile",
        "WangStoneHitBehaviour",
        "ProjectileTileMarkBehaviour",
        "EnvTileMarkInRangeBehaviour",
    ];
    let mut own = Shipped::open();
    for name in unavailable {
        assert!(
            !own.prefabs.schema.keys().any(|k| short(k) == name),
            "add a shipped projectile fixture for {name}"
        );
    }
    let known = |name: &&str| {
        *name != NEW
            && *name != "SummonEnemyBehaviour"
            && !PULLS.contains(name)
            && !unavailable.contains(name)
    };
    let entries: BTreeSet<_> = entries.chain(parts).filter(known).collect();
    let built_entries = BUILT.iter().map(|(name, _)| *name);
    assert_eq!(entries, built_entries.collect());
    let keys = own.prefabs.assets.keys().filter(|(kind, _)| *kind == SHOT);
    let keys: Vec<_> = keys.map(|(_, key)| key.clone()).collect();
    let mut left = entries;
    for key in &keys {
        let later = LATER.iter().find(|(own, _)| own == key);
        if let Some((_, names)) = later {
            let why = own.projectile(key).unwrap_err();
            let mut found: Vec<_> = why.failures().iter().map(missing).collect();
            found.sort();
            found.dedup();
            assert_eq!(found, *names, "{key}: {why:?}");
            silence(&mut own, key);
            for name in *names {
                if own.record(key).contains(name) {
                    own.drop(SHOT, key, name);
                }
            }
        }
        let data = match own.projectile(key) {
            Ok(data) => data,
            // Its selector or its template is of P6.
            Err(_) if later.is_some() => continue,
            Err(why) => panic!("{key}: {why}"),
        };
        let record: Vec<Value> = serde_json::from_str(own.record(key)).unwrap();
        let root = &record[0][0];
        let mut expected = Vec::new();
        for object in record.iter().filter(|part| part[2][0][1] == *root) {
            let class = object[1].as_str().unwrap();
            let name = short(class);
            let is_part = class.starts_with("Torappu.Battle.Projectiles.");
            if is_part || name.ends_with("Projectile") {
                let entry = BUILT.iter().find(|(own, _)| *own == name);
                let (_, becomes) = entry.unwrap_or_else(|| panic!("{key}: {name}"));
                expected.push(*becomes);
                left.remove(name);
            }
        }
        let parts = data.parts.iter().map(|part| built(part));
        let found: Vec<_> = std::iter::once(built(&data.class)).chain(parts).collect();
        assert_eq!(found, expected, "{key}");
    }
    assert!(left.is_empty(), "no shipped prefab for {left:?}");
}
/// A row of the table that no game has.
const NEW: &str = "Registered";
/// One row is all that a new part with colliders needs, to be read in its place and to turn with its movement.
#[test]
fn a_new_part_is_built_by_its_row_alone() {
    let mut own = Shipped::open();
    let key = "projectile_portlexi";
    silence(&mut own, key);
    let circle = ("CircleCollider2D", "m_Offset");
    own.set(SHOT, key, circle, json!(["3f000000", "00000000"]));
    let record: Value = serde_json::from_str(own.record(key)).unwrap();
    let body = json!([0, record[1][0]]);
    own.set(SHOT, key, ("SimpleProjectile", "_bodyTransform"), body);
    own.set(
        SHOT,
        key,
        ("AdvancedMovement", "_freezeRotationXY"),
        json!(1),
    );
    let before = format!("{:?}", own.projectile(key).unwrap().parts);
    assert!(before.contains("turns: Some(Flat)") && before.contains("Hits"));
    let parts = "Torappu.Battle.Projectiles.";
    let old = format!("{parts}HitBehaviour");
    let rename = |own: &mut Shipped, name: &str| {
        let new = format!("{parts}{name}");
        let schema = own.prefabs.schema.remove(&old).unwrap();
        own.prefabs.schema.insert(new.clone(), schema);
        own.change(SHOT, key, |_, record| {
            let part = record.iter_mut().find(|part| part[1] == *old);
            part.unwrap()[1] = json!(new);
        });
    };
    let mut other = Shipped::open();
    other.prefabs.assets = own.prefabs.assets.clone();
    rename(&mut own, NEW);
    assert_eq!(format!("{:?}", own.projectile(key).unwrap().parts), before);
    rename(&mut other, "Unregistered");
    let why = other.projectile(key).unwrap_err();
    assert_eq!(
        why.failures().iter().map(missing).collect::<Vec<_>>(),
        ["Unregistered"]
    );
}
/// The class that a failure misses.
fn missing(why: &Failure) -> &str {
    match why {
        Failure::Unregistered { class, .. } => class,
        Failure::Refused { path, rule, .. } if rule.text() == "not registered" => {
            path.rsplit([' ', '.']).next().unwrap()
        }
        other => panic!("{other:?}"),
    }
}
/// The one field that is refused, after the name of the component, and why.
fn refused(why: std::result::Result<Arc<ProjectileData>, LoadError>) -> (String, String) {
    let why = why.unwrap_err();
    let [Failure::Refused { path, rule, .. }] = why.failures() else {
        panic!("{why}");
    };
    (path.clone(), rule.text().to_owned())
}

#[test]
fn the_abilities_for_projectiles_come_out_of_shipped_prefabs() {
    let mut own = Shipped::open();
    // Neighbours and a range that come with P6.
    let (logos, yu) = (AssetKind::Character, AssetKind::Skill);
    let thorn = "thorn2_equip_1_1_p1";
    own.drop(logos, thorn, "AddBuffViaProjectileAuraBehaviour");
    own.drop(logos, "char_4133_logos", "BuffDuringCastingFixed");
    own.change(yu, "skchr_yu_3", |_, record| {
        for part in record
            .iter_mut()
            .filter(|part| part[1] == "Torappu.Battle.InfiniteLineRange")
        {
            part[1] = json!("Torappu.Battle.EmptyRange");
            part[2].as_array_mut().unwrap().truncate(5);
        }
    });
    for (kind, key, class, found) in [
        (
            yu,
            "skchr_chyue_3",
            "RangedAttack",
            "class: Ranged { base: BasicAttack",
        ),
        (
            yu,
            "skchr_kroos_1",
            "MultiRangedAttack",
            "kind: Several { later: [], last: None, mounts: [], first_places: false }",
        ),
        (
            logos,
            "char_4133_logos",
            "EliminateProjectileAbility",
            "class: Eliminate(",
        ),
        (
            yu,
            "skchr_logos_3",
            "ProjectileAuraAbility",
            "class: ProjectileAura(Check { graphic_exclude: false, side: 2,",
        ),
        (
            yu,
            "skchr_logos_3",
            "ProjectileAuraAbility",
            "behaviours: [MoveScale(1.0)]",
        ),
        (
            yu,
            "skchr_yu_3",
            "ProjectileAuraAbility",
            "behaviours: [ProbEliminate { on_enter: true }]",
        ),
        // Its ProjectileValidator asks for an ALCHEMY_UNIT.
        (
            logos,
            thorn,
            "ProjectileAuraAbility",
            "class: ProjectileAura(Check { graphic_exclude: true, side: 1, kind: Some(1)",
        ),
    ] {
        let made = own.ability(kind, key, class);
        let made = made.unwrap_or_else(|why| panic!("{key} {class}: {why}"));
        let text = format!("{:?}", made.specs.last().unwrap());
        assert!(text.contains(found), "{key} {class}: {text}");
        if class == "EliminateProjectileAbility" {
            let selector = made.specs.last().unwrap().selector.unwrap();
            let selector = format!("{:?}", made.searches.selectors[selector.0].class);
            assert!(selector.starts_with("OfProjectiles"), "{selector}");
        }
    }
}

/// The node of each class, and the projectile that it asks for on the way.
#[test]
fn the_nodes_for_projectiles_come_out_of_shipped_data() {
    let own = Shipped::open();
    let key = "projectile_crossbow";
    let mut board = Blackboard::default();
    board.put("projectile", BlackboardValue::String(key.into()));
    for (name, nodes) in [
        ("trap_barrel_t_1[projectile]", &["Emit {"][..]),
        ("ines_s_3", &["FromManaged {", "FinishManaged("]),
    ] {
        let requests = vec![wanted(name)];
        let text = own.reads_with(requests, &[], &board, |_, user, templates| {
            let to = crate::parts::node::Subject { own: true };
            templates.read(&[(name, to)], &board, user)?;
            assert_eq!(templates.shots.keys().collect::<Vec<_>>(), [key]);
            Ok(format!("{:?}", templates.read[name].lists))
        });
        let text = text.unwrap();
        for node in nodes {
            assert!(text.contains(node), "{name} {node}: {text}");
        }
    }
    let mut own = own;
    silence(&mut own, "projectile_enemy_shchmr_fire_damage");
    let data = own.projectile("projectile_enemy_shchmr_fire").unwrap();
    let node =
        r#"FromProjectile { key: Some("projectile_enemy_shchmr_fire_damage"), offset: None }"#;
    assert!(
        format!("{:?}", data.parts).contains(node),
        "{:?}",
        data.parts
    );
}

/// AOEDamage 322E594 around its target by `_useRadius`, as fifty-four templates have it.
#[test]
fn an_area_by_its_radius_comes_out_of_shipped_data() {
    let own = Shipped::open();
    let board = Blackboard::default();
    let name = "enemy_ltndru[AOE]";
    let text = own.reads_with(vec![wanted(name)], &[], &board, |_, user, templates| {
        let to = crate::parts::node::Subject { own: true };
        templates.read(&[(name, to)], &board, user)?;
        Ok(format!("{:?}", templates.read[name].lists))
    });
    let text = text.unwrap();
    assert!(text.contains("Radius("), "{text}");
}

pub(crate) fn character_filter(changes: &[(&str, Value)]) -> crate::engine::Validator {
    let mut validator = None;
    Shipped::scan(
        Path::new("prefab_data"),
        Some("enemy/enemy_10028_vtswd"),
        changes,
        |_, _, h| {
            let id = -2194919829962096393_i64;
            let c = &h.components[&h.ids[&id]];
            validator = Some(
                Faults::read(|f| ability::read_validator(f, h, c, None, &mut Vec::new())).unwrap(),
            );
        },
    );
    validator.unwrap()
}
pub(crate) fn marbles_talent() -> Arc<dyn crate::entity::TalentClass> {
    let mut class = None;
    Shipped::scan(
        Path::new("prefab_data"),
        Some("enemy/enemy_10111_ymgpck"),
        &[],
        |_, _, h| {
            let c = &h.components[&h.ids[&2250848747983318025]];
            class = Some(
                Faults::read(|f| {
                    crate::parts::find(crate::parts::TALENTS, short(c.name)).unwrap()(
                        &mut Raw(f, &c.data),
                        &mut Vec::new(),
                    )
                })
                .unwrap(),
            );
        },
    );
    class.unwrap()
}
pub(crate) fn enemy_class(key: &str) -> Arc<dyn crate::engine::UnitClass> {
    let mut class = None;
    Shipped::scan(Path::new("prefab_data"), Some(key), &[], |_, _, h| {
        class = h.components.values().find_map(|c| match &c.kind {
            Kind::Enemy(unit) if c.owner == 0 => Some(unit.class.as_ref().unwrap().clone()),
            _ => None,
        });
    });
    class.unwrap()
}
pub(crate) fn stack_selector() -> Arc<dyn crate::engine::SelectorClass> {
    let mut class = None;
    Shipped::scan(
        Path::new("prefab_data"),
        Some("enemy/enemy_10193_ubhh"),
        &[("_keepMinistAsCnt", json!(1))],
        |_, _, h| {
            let c = &h.components[&h.ids[&7450134683177979873]];
            class = Some(
                Faults::read(|f| {
                    crate::parts::find(crate::parts::SELECTORS, short(c.name)).unwrap()(&mut Raw(
                        f, &c.data,
                    ))
                })
                .unwrap(),
            );
        },
    );
    class.unwrap()
}
pub(crate) fn shipped_selector(
    root: &str,
    key: &str,
    id: i64,
    searches: &mut crate::entity::Searches,
) -> crate::entity::SelectorId {
    let mut slot = None;
    Shipped::scan(Path::new(root), Some(key), &[], |_, _, h| {
        slot = Some(
            Faults::read(|f| Ok(search::selector(f, h, Some(id), false)?.set_up(searches)))
                .unwrap(),
        );
    });
    slot.unwrap()
}
pub(crate) fn pick<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
    use crate::parts::node::node_name;
    match v {
        Value::Object(m)
            if m.get("$type")
                .and_then(Value::as_str)
                .is_some_and(|s| node_name(s) == name) =>
        {
            Some(v)
        }
        Value::Object(m) => m.values().find_map(|x| pick(x, name)),
        Value::Array(a) => a.iter().find_map(|x| pick(x, name)),
        _ => None,
    }
}
pub(crate) fn scheduler_nodes(
    rows: &[(&str, &str)],
    run: &mut crate::stage::Run,
) -> Vec<crate::engine::action::ActionList> {
    let own = Shipped::open();
    let file = own.buff_templates();
    let raw = Log::load(|log| log.json(&file)).unwrap();
    let board = Blackboard::default();
    let requests = rows
        .iter()
        .filter(|(_, key)| !key.ends_with(".json"))
        .map(|(_, key)| wanted(key))
        .chain([wanted("empty")])
        .collect();
    own.reads_with(requests, &[], &board, |_, user, templates| {
        let lists = rows
            .iter()
            .map(|&(name, key)| {
                let list = if key.ends_with(".json") {
                    let raw = Log::load(|log| log.json(Path::new(key))).unwrap();
                    if name == "SummonTrackingEnemyWithFixedDirection" {
                        let row = raw
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|row| row[0] == 179321124354444334_i64)
                            .unwrap();
                        let actions = row[2]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find_map(|v| v.get(0)?.as_str().filter(|s| s.contains(name)))
                            .unwrap();
                        serde_json::from_str(actions).unwrap()
                    } else {
                        raw
                    }
                } else {
                    Value::Array(vec![
                        pick(&raw[key], name)
                            .unwrap_or_else(|| panic!("{key} {name}"))
                            .clone(),
                    ])
                };
                assert!(pick(&list, name).is_some());
                Log::load(|log| {
                    templates.ability_actions(
                        Field::root(log, &file, &list),
                        &board,
                        User {
                            log,
                            path: name,
                            ..user
                        },
                    )
                })
                .unwrap_or_else(|e| panic!("{name} in {key}: {e}"))
            })
            .collect();
        run.templates.append(&mut templates.read);
        Ok(lists)
    })
    .unwrap()
}

/// Resolve each deck and deployment action in isolation from unrelated siblings in its list.
#[test]
fn shipped_card_and_deployment_nodes() {
    let rows = [
        ("CreateCardBuff", "sleep_withdraw[force]"),
        ("Withdraw", "sleep_withdraw[force]"),
        ("RechargeToken", "charge_token[born]"),
        ("FinishCardBuff", "chiave_t_1[deck]"),
        ("KillTokens", "die_to_kill_token"),
        ("CheckBuildableType", "hmau_t_1"),
        ("SwitchRallyPointCategory", "crab_s_1[listener]"),
        ("RallyPointReborn", "crab_t_1[start]"),
        ("CheckFirstRallyPointMode", "bstalk_s_1"),
        ("CheckBuildCnt", "lava2_t_1"),
        ("WithdrawTokens", "kalts_t_withdraw_token"),
        ("CreateCardBuffToMyToken", "free_summon[card]"),
        ("SetWithdrawCostRecoverRatio", "bpipe_e_trait[gaincost]"),
        ("CheckContainsCardBuff", "nearl2_t_1[mark]"),
        ("ModifyAttributeRawDataByEntity", "trap_ftshad_overlapped"),
        ("CreateDeckBuff", "enemy_mjcdog_char"),
        ("AssignCardUIDToBlackBoard", "enemy_mjcdog_char"),
        ("FinishCardBuffsByKey", "enemy_mjcdog_char[mark]"),
        (
            "CheckBuildableTypeOfCharacterRootTile",
            "enemy_xdbird_t[land_trigger]",
        ),
        ("RespawnCharacter", "trap_pycfly_s"),
        (
            "ApplyDeployCostPostDelta",
            "common_apply_deploy_cost_post_delta",
        ),
        ("ModifyCostIncreaseTime", "bhrjst_t_1[cost_inc]"),
        ("AddCostTimerModifier", "enemy_mpprme_inreborn"),
        ("RemoveCostTimerModifier", "enemy_mpprme_inreborn"),
        (
            "FinishDeckBuffByKey",
            "legion_trap_bqmlee_add_max_profession_level",
        ),
        (
            "Svash2RemoveCardOverrideByCardUid",
            "svash2_s_3[deck_build]",
        ),
        ("Svash2LRCardPositionSwap", "svash2_s_3[sort_once]"),
        (
            "RefreshTokenRespawnTimerUsingCurrentPeriod",
            "radian_e_002_t[token_card_buff]",
        ),
        (
            "RefreshTokenDeployAndStackCnt",
            "radian_e_002_t[token_card_buff]",
        ),
        ("ForceRechargeToken", "aphris_sk3[token-withdraw]"),
        ("ResetTokenRespawnTime", "aphris_sk3[token-withdraw]"),
        ("ReturnDeployCost", "return_deploy_cost"),
    ];
    let own = Shipped::open();
    let file = own.buff_templates();
    let raw = Log::load(|log| log.json(&file)).unwrap();
    let board = Blackboard::default();
    let requests = rows
        .iter()
        .map(|(_, key)| wanted(key))
        .chain([wanted("empty")])
        .collect();
    own.reads_with(requests, &[], &board, |_, user, templates| {
        let mut errors = Vec::new();
        for (name, key) in rows {
            let node = pick(&raw[key], name).unwrap_or_else(|| panic!("{key} {name}"));
            let mut one = Value::Array(vec![node.clone()]);
            let mut load = |one: &Value| {
                Log::load(|log| {
                    templates.ability_actions(
                        Field::root(log, &file, one),
                        &board,
                        User {
                            log,
                            path: name,
                            ..user
                        },
                    )
                })
            };
            if name == "Svash2LRCardPositionSwap" {
                let why = load(&one).unwrap_err();
                assert_eq!(
                    why.failures().iter().map(missing).collect::<Vec<_>>(),
                    ["AssignValueToBB", "FilterByBlackboardValue"]
                );
                one[0]["_deckBuff"]["buff"]["templateKey"] = json!("empty");
            }
            if let Err(why) = load(&one) {
                errors.push((name, why));
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
        Ok(())
    })
    .unwrap();
}

/// BounceHitBehaviour and ScatteredProjectileHitBehaviour of the two examples ask a NearestRangeSelector.
#[test]
fn the_nearest_range_selector_comes_out_of_shipped_prefabs() {
    let own = Shipped::open();
    for key in ["projectile_chr_archet_s1", "projectile_chr_archet_s2"] {
        let data = own.projectile(key).unwrap();
        assert!(
            format!("{:?}", data.parts).contains("class: Nearest"),
            "{key}"
        );
    }
}

#[test]
fn a_reference_to_another_class_or_to_itself_is_refused_with_its_path() {
    let first = "projectile_chr_archet_s1";
    let hits = "ScatteredProjectileHitBehaviour";
    // The root GameObject has an id and is no component.
    let root = |own: &Shipped, key: &str| {
        let record: Value = serde_json::from_str(own.record(key)).unwrap();
        json!([0, record[0][0]])
    };
    for (key, class, field) in [
        (first, "SimpleProjectile", "_bodyTransform"),
        (first, hits, "_selector"),
        ("projectile_frstar_s1", "HitBehaviour", "_rangeToLoad"),
        (
            "projectile_chr_archet_s2",
            "BounceHitBehaviour",
            "_bounceConditionValidator",
        ),
    ] {
        let mut own = Shipped::open();
        let object = root(&own, key);
        own.set(SHOT, key, (class, field), object);
        let (path, _) = refused(own.projectile(key));
        assert!(
            path.starts_with(&format!("{key} {class}")) && path.ends_with(field),
            "{path}"
        );
    }
    // One that launches itself, and two that launch each other.
    let second = "projectile_chr_archet_s1_2";
    for (next, chain) in [
        (first, vec![first, first]),
        (second, vec![first, second, first]),
    ] {
        let mut own = Shipped::open();
        let text = own.record(first).to_owned();
        own.prefabs.assets.insert((SHOT, second.into()), text);
        own.set(SHOT, first, (hits, "_projectileKey"), json!(next));
        own.set(SHOT, second, (hits, "_projectileKey"), json!(first));
        let (path, rule) = refused(own.projectile(first));
        let keys: Vec<_> = path
            .split([' ', '.'])
            .filter(|part| part.starts_with("projectile_"))
            .collect();
        assert_eq!(
            (keys, rule.contains("launches itself")),
            (chain, true),
            "{path}"
        );
    }
}

/// `projectile_angel` has an offset and no other body, `projectile_yuki_s2` another body without a collider.
#[test]
fn an_offset_is_refused_only_if_a_collider_moves_with_it() {
    let (field, offset) = (
        ("AdvancedMovement", "_randomOffset"),
        json!(["3f800000", "00000000", "00000000"]),
    );
    let mut own = Shipped::open();
    assert!(own.projectile("projectile_angel").is_ok());
    let key = "projectile_yuki_s2";
    own.set(SHOT, key, field, offset);
    assert!(own.projectile(key).is_ok());
    own.change(SHOT, key, |_, record| {
        let circle = record
            .iter()
            .position(|own| own[1] == "CircleCollider2D")
            .unwrap();
        let below = record
            .iter()
            .rposition(|own| own[1] == "GameObject")
            .unwrap();
        let (id, body) = (record[circle][0].clone(), record[below][0].clone());
        let own = record[0][2][0].as_array_mut().unwrap();
        own.retain(|pair| pair[0][1] != id);
        record[circle][2][0] = json!([0, body]);
        record[below][2][0]
            .as_array_mut()
            .unwrap()
            .push(json!([[0, id]]));
    });
    let (path, _) = refused(own.projectile(key));
    assert!(
        path.starts_with(key) && path.ends_with("_randomOffset"),
        "{path}"
    );
}

/// Its circle lies beside the body, so which way that turns about the flight would matter.
#[test]
fn a_body_that_turns_to_the_camera_is_refused_only_beside_its_axis() {
    let mut own = Shipped::open();
    let key = "projectile_portlexi";
    silence(&mut own, key);
    // A circle around the flight.
    assert!(own.projectile(key).is_ok());
    let turns = |own: &Shipped| format!("{:?}", own.projectile(key).unwrap().parts);
    assert!(turns(&own).contains("turns: None"));
    let circle = ("CircleCollider2D", "m_Offset");
    own.set(SHOT, key, circle, json!(["3f000000", "00000000"]));
    assert!(
        turns(&own).contains("turns: None"),
        "its body is another object"
    );
    let record: Value = serde_json::from_str(own.record(key)).unwrap();
    let body = json!([0, record[1][0]]);
    own.set(SHOT, key, ("SimpleProjectile", "_bodyTransform"), body);
    own.set(SHOT, key, circle, json!(["00000000", "3f000000"]));
    assert!(turns(&own).contains("turns: Some(Camera)"));
    own.set(SHOT, key, circle, json!(["3f000000", "00000000"]));
    let (path, _) = refused(own.projectile(key));
    assert!(path.ends_with("_freezeRotationXY"), "{path}");
    for (field, turn) in [
        ("_freezeRotationZ", "Rising"),
        ("_freezeRotationXY", "Flat"),
    ] {
        own.set(SHOT, key, ("AdvancedMovement", field), json!(1));
        assert!(
            turns(&own).contains(&format!("turns: Some({turn})")),
            "{field}"
        );
    }
}

/// FP holds less than 2^31 seconds. One below zero is as good as any other number here.
#[test]
fn a_lifetime_is_refused_by_its_field_if_no_fp_has_it() {
    let key = "projectile_crossbow";
    let life = |bits: &str| {
        let mut own = Shipped::open();
        own.set(SHOT, key, ("SimpleProjectile", "_lifeTime"), json!(bits));
        own.projectile(key)
    };
    for (bits, time) in [
        ("bf800000", -1f32),
        ("4effffff", 2147483520.),
        ("ceffffff", -2147483520.),
    ] {
        let text = format!("{:?}", life(bits).unwrap().class);
        assert!(text.contains(&format!("time: {time:?}")), "{text}");
    }
    for (bits, rule) in [
        ("4f000000", "require FP-representable seconds"),
        ("cf000000", "require FP-representable seconds"),
        ("7fc00000", "require a finite number"),
    ] {
        let expected = (format!("{key} SimpleProjectile._lifeTime"), rule.to_owned());
        assert_eq!(refused(life(bits)), expected, "{bits}");
    }
}

/// The two bits of a heading by its target, which an inertia asks for once more (2ED19E8).
#[test]
fn a_heading_by_the_target_is_kept_beside_that_of_the_source() {
    let key = "projectile_crossbow";
    let movement = "AdvancedMovement";
    for (field, keeps) in [
        ("_useSourceToTargetArcAngleWithRatio", true),
        ("_useSourceToTargetRandomArcAngleStart", true),
        ("_useSourceDirection", false),
    ] {
        let mut own = Shipped::open();
        own.set(SHOT, key, (movement, "_useSourceDirection"), json!(1));
        own.set(SHOT, key, (movement, field), json!(1));
        let text = format!("{:?}", own.projectile(key).unwrap().parts);
        assert!(text.contains(&format!("keeps_heading: {keeps}")), "{text}");
    }
}

/// Nobody names the template but the projectile that a board names, and the one that this launches.
#[test]
fn the_templates_of_a_projectile_are_collected_along_the_way_to_it() {
    let own = Shipped::open();
    let mut board = Blackboard::default();
    board.put(
        "projectile",
        BlackboardValue::String("projectile_amgoat_s2".into()),
    );
    let found = |own: &Shipped, board: &Blackboard| {
        let (data, prefabs) = (&own.data, &own.prefabs);
        let (requests, launchers) = (std::iter::empty(), std::iter::empty());
        let boards = std::iter::once(board);
        let found =
            Log::load(|log| collect::templates(log, data, requests, prefabs, launchers, boards));
        found.unwrap().contains_key("amgoat_s_2")
    };
    assert!(found(&own, &board));
    assert!(!found(&own, &Blackboard::default()));
    let mut own = own;
    let first = "projectile_chr_archet_s1";
    own.set(
        SHOT,
        first,
        ("ScatteredProjectileHitBehaviour", "_projectileKey"),
        json!("projectile_amgoat_s2"),
    );
    board.put("projectile", BlackboardValue::String(first.into()));
    assert!(found(&own, &board));
}
