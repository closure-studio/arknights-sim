//! Shipped components read by the stage readers.
use super::ability::{Components, Sources};
use super::common::short;
use super::projectile::Launcher;
use super::*;
use crate::engine::{Blackboard, BlackboardValue, Buff, Shape};
use crate::entity::{AbilitySpec, BuffData, ProjectileData, Searches};
use crate::parts::buff::Request;
use crate::parts::node::{Templates, User};
use crate::parts::{NODES, PROJECTILE_PARTS, PROJECTILES};
use crate::read::{Failure, LoadError};
use crate::stage::{GameData, collect};
use serde_json::json;
use std::collections::BTreeSet;

pub(crate) fn prohibit(p: &PrefabData) -> crate::parts::ability::passive::Prohibit {
    let file = Path::new("data/prefabs/enemy/enemy_8017_vcblva.json");
    Log::load(|log| {
        let record = p
            .value(log, AssetKind::Enemy, "enemy_8017_vcblva")?
            .unwrap();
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
    let file = Path::new("data/prefabs/tile/tile_puddle.json");
    Log::load(|log| {
        p.with_hierarchy(
            log,
            p.value(log, AssetKind::Tile, "tile_puddle")?.unwrap(),
            |h| {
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
            },
        )
    })
    .unwrap()
}

/// Keep the shipped executor and its system, without the unsupported sight managers.
pub(crate) fn tile_buff_only(key: &str) -> PrefabData {
    let mut p = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let kind = AssetKind::EnvSystem;
    p.scripts(&Log::default(), kind, key).unwrap();
    let row = p.records.get_mut(&kind).unwrap().get_mut(key).unwrap();
    let record = row.loaded.get_mut().unwrap().as_mut().unwrap();
    let Part::Scripts(scripts) = &mut record.part else {
        unreachable!()
    };
    scripts.retain(|c| {
        matches!(
            c.name.as_str(),
            "GlobalEnvSystem" | "EnvEnableBuffToTargetsOnTile"
        )
    });
    p
}

pub(crate) static LEVEL_INPUTS: std::sync::LazyLock<PrefabData> =
    std::sync::LazyLock::new(|| PrefabData::open(Path::new("data/prefabs")).unwrap());
#[test]
fn wiring_device_uses_the_token_record_reader_before_placement() {
    use crate::stage::{preset::Presets, rune::Rules};
    let file = Path::new("data/gamedata/levels/obt/main/level_main_05-09.json");
    let load = |p: &PrefabData| {
        let members = GameData::open(Path::new("data/gamedata")).unwrap();
        Log::load(|log| {
            let v = log.json(file)?;
            let mut row = Field::root(log, file, &v).object()?;
            Presets::read(&mut row, &Rules::default(), p, &members.members)
        })
    };
    let key = "trap_007_ballis";
    let placed = load(&LEVEL_INPUTS).unwrap().placed;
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

#[test]
fn global_components_use_serialized_masks_boards_and_events() {
    use crate::stage::effects::{Effects, Input};
    let shipped = Shipped::open();
    let load = |key: &str| {
        Log::load(|log| {
            let mut effects = Effects::default();
            let input = Input {
                key: key.into(),
                ..Default::default()
            };
            effects.load(log, &shipped.data, &shipped.prefabs, input)?;
            Ok(effects)
        })
    };
    for key in [
        "rogue_5_modify_cost[token&trap]",
        "sandbox_v3_relic_global_buff_id4",
        "act27side_enemy_global_buff",
    ] {
        let effects = load(key).unwrap_or_else(|e| panic!("{key}: {e}"));
        assert_eq!(effects.globals.len(), 1);
    }
    let bad = load("act1vautochess_aceffect_band_1").err().unwrap();
    assert!(
        bad.to_string().contains("ON_BUFF_START[0]: null action"),
        "{bad}"
    );
}

#[test]
fn dynamic_ability_resolves_its_own_components_and_templates() {
    let shipped = Shipped::open();
    let p = &shipped.prefabs;
    let key = "act2multi_resistance_in_range";
    let mut board = Blackboard::default();
    board.put("key", BlackboardValue::String(key.into()));
    let record = Log::load(|log| p.dynamic_record(log, key)).unwrap();
    let row = shipped
        .reads(&[record], &board, |_, user, templates| {
            let mut combat = Shipped::combat("enemy_1002_nsabr");
            p.dynamic(user, &board, false, &mut combat, templates)
        })
        .unwrap();
    assert_eq!(&*row.name, key);
    assert!(row.root.0 < row.graph.len());
}

pub(crate) fn late_opera() -> Vec<crate::stage::story::Opera> {
    use crate::stage::{effects::Effects, story::read_opera};
    let file = Path::new("operaConfig");
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let mut p = PrefabData::open(Path::new("data/prefabs")).unwrap();
    p.manifest = "tests/level_inputs/manifest.json".into();
    Log::load(|log| {
        read_opera(
            &data,
            &p,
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
    pub(crate) fn record(&self, key: &str) -> &str {
        self.prefabs
            .asset_record(AssetKind::Projectile, key)
            .unwrap()
    }
    pub(crate) fn open() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        Self {
            prefabs: PrefabData::open(&root.join("data/prefabs")).unwrap(),
            data: GameData::open(&root.join("data/gamedata")).unwrap(),
        }
    }
    pub(super) fn sample<T>(
        key: &str,
        changes: &[(&str, Value)],
        visit: impl FnOnce(&Path, &Value, &Hierarchy<'_>) -> T,
    ) -> T {
        let (name, key) = key.split_once('/').unwrap();
        let kind = KINDS.iter().find(|r| r.0 == name).unwrap().1;
        let p = &*LEVEL_INPUTS;
        let file = &p.entry(kind, key).unwrap().file;
        let mut record = p
            .load(&Log::default(), kind, key)
            .unwrap()
            .unwrap()
            .value
            .clone();
        for (field, value) in changes {
            set_field(
                &p.schema,
                record.as_array_mut().unwrap(),
                None,
                field,
                value.clone(),
            );
        }
        let seen = Seen::default();
        let h = hierarchy(file, &record, &p.schema, &seen).unwrap();
        visit(file, &record, &h)
    }

    pub(super) fn buff_templates(&self) -> PathBuf {
        self.data.root.join("battle/buff_template_data.json")
    }

    /// The record of an asset, or of a module, whatever `kind` is then.
    fn text(&self, kind: AssetKind, key: &str) -> &str {
        let kind = if self.prefabs.contains(AssetKind::Module, key) {
            AssetKind::Module
        } else {
            kind
        };
        self.prefabs.record(kind, key).unwrap().unwrap()
    }
    fn replace(&mut self, kind: AssetKind, key: &str, text: String) {
        let kind = if self.prefabs.contains(AssetKind::Module, key) {
            AssetKind::Module
        } else {
            kind
        };
        let row = self
            .prefabs
            .records
            .get_mut(&kind)
            .unwrap()
            .get_mut(key)
            .unwrap();
        let value = serde_json::from_str(&text).unwrap();
        row.loaded = OnceLock::from(Ok(Box::new(Loaded {
            text,
            value,
            part: Part::Raw,
            tree: Arc::default(),
        })));
    }
    /// Its record, after this `change`. Each object is `[id, class, fields]`.
    pub(crate) fn change(
        &mut self,
        kind: AssetKind,
        key: &str,
        change: impl FnOnce(&Self, &mut Vec<Value>),
    ) {
        let mut record: Vec<Value> = serde_json::from_str(self.text(kind, key)).unwrap();
        change(self, &mut record);
        self.replace(kind, key, serde_json::to_string(&record).unwrap());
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
    /// With these effects in its index, each of which draws once as it is made.
    pub(crate) fn effects(&mut self, keys: &[&str]) -> Arc<crate::parts::effect::Index> {
        let turn = json!([{
            "$type": "EffectRandomRotate", "_ignoreOwnerValid": true,
            "_rotateAlongXAxis": true, "_rotateAlongYAxis": false, "_rotateAlongZAxis": false,
            "_minRotateAngleAlongXAxis": 0, "_maxRotateAngleAlongXAxis": 1,
        }]);
        let all: BTreeMap<_, _> = keys.iter().map(|key| (*key, &turn)).collect();
        let (file, value) = (Path::new("effects/index.json"), json!({"effects": all}));
        let read = |log: &Log| crate::parts::effect::Index::read(Field::root(log, file, &value));
        let index = Arc::new(Log::load(read).unwrap());
        self.prefabs.effects = Some(index.clone());
        index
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
        self.ability_on(kind, key, class, &Blackboard::default())
    }
    pub(crate) fn ability_on(
        &self,
        kind: AssetKind,
        key: &str,
        class: &str,
        board: &Blackboard,
    ) -> std::result::Result<ShippedAbility, LoadError> {
        self.ability_with_clips(kind, key, class, board, None)
    }
    fn ability_with_clips(
        &self,
        kind: AssetKind,
        key: &str,
        class: &str,
        board: &Blackboard,
        clips: Option<&crate::entity::Clips>,
    ) -> std::result::Result<ShippedAbility, LoadError> {
        let kind = if self.prefabs.contains(AssetKind::Module, key) {
            AssetKind::Module
        } else {
            kind
        };
        let record = self
            .prefabs
            .value(&Log::default(), kind, key)
            .unwrap()
            .unwrap();
        self.reads(&[record], board, |f, user, templates| {
            self.prefabs.with_hierarchy(user.log, record, |h| {
                let mut searches = Searches::default();
                let mut src = Sources {
                    hierarchy: h,
                    searches: &mut searches,
                    prefabs: &self.prefabs,
                    board,
                    user,
                    templates: Some(templates),
                    clips,
                    hooks: &[],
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
        launchers: &[&Value],
        board: &Blackboard,
        read: impl FnOnce(&Faults<'_>, User<'_>, &mut Templates<'_>) -> Checked<T>,
    ) -> std::result::Result<T, LoadError> {
        self.reads_with(Vec::new(), launchers, board, read)
    }
    fn reads_with<T>(
        &self,
        mut requests: Vec<Request>,
        launchers: &[&Value],
        board: &Blackboard,
        read: impl FnOnce(&Faults<'_>, User<'_>, &mut Templates<'_>) -> Checked<T>,
    ) -> std::result::Result<T, LoadError> {
        Log::load(|log| {
            let (data, prefabs) = (&self.data, &self.prefabs);
            let launchers = launchers.iter().map(|text| prefabs.named(text));
            launchers
                .clone()
                .for_each(|record| asked(&record, &mut requests));
            let boards = std::iter::once(board);
            let raw = collect::templates(log, data, requests.iter(), prefabs, launchers, boards)?;
            let tables = (&data.buffs, &data.breaks);
            let mut templates =
                Templates::new(NODES, &raw.templates, tables, (&data.root, prefabs));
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

/// Read one serialized grant without requiring every other effect of the ability.
pub(crate) fn inline_buff(asset: &str, class: &str, key: &str) -> Arc<BuffData> {
    Shipped::sample(asset, &[], |_, _, h| {
        let c = h
            .components
            .values()
            .find(|c| short(c.name) == class)
            .unwrap();
        Faults::read(|f| super::talent::buffs(f, c, "_buffs", |_, _| {}))
            .unwrap()
            .into_iter()
            .find_map(|r| match r {
                Request::Own(data) if data.key == key => Some(data),
                _ => None,
            })
            .unwrap()
    })
}

/// Shipped::change stores raw records. Run the normal decoder on the edited inputs.
fn decode_part<'a>(p: &'a mut PrefabData, kind: AssetKind, key: &str) -> &'a mut Part {
    let record = p.entry(kind, key).unwrap();
    let value = p.value(&Log::default(), kind, key).unwrap().unwrap();
    let (part, tree) = Log::load(|log| p.decode(log, kind, key, record, value, None)).unwrap();
    let row = p.records.get_mut(&kind).unwrap().get_mut(key).unwrap();
    let loaded = row.loaded.get_mut().unwrap().as_mut().unwrap();
    (loaded.part, loaded.tree) = (part, tree);
    &mut loaded.part
}

fn decode_unit<'a>(p: &'a mut PrefabData, key: &str) -> &'a mut FighterData {
    let kind = p.unit_kind(key).unwrap();
    let Part::Unit(unit) = decode_part(p, kind, key) else {
        unreachable!()
    };
    unit
}

/// Keep the deployed hosts, their talents and the tokens' preview modifiers. No token attacks here.
pub(crate) fn stock_prefabs() -> PrefabData {
    use AssetKind::{Character, Token};
    let mut own = Shipped::open();
    // These local animators belong to Character roots. Supply just the missing Token fields
    // from a finite DEFAULT-policy root so that the ordinary card reader can run.
    let mine = LEVEL_INPUTS
        .value(&Log::default(), Token, "token_10013_robin_mine")
        .unwrap()
        .unwrap();
    let token = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r[1] == "Torappu.Battle.Token")
        .unwrap();
    let local = [
        "token_10010_folivo_car",
        "token_10004_otter_motter",
        "token_10003_cgbird_bird",
    ];
    for key in local {
        own.change(Token, key, |_, rows| {
            let root = rows
                .iter_mut()
                .find(|r| r[1] == "Torappu.Battle.Character")
                .unwrap();
            root[1] = token[1].clone();
            let fields = root[2].as_array_mut().unwrap();
            fields.extend_from_slice(&token[2].as_array().unwrap()[fields.len()..]);
        });
    }
    // Ray's bullet UI and HunterBulletTrigger are not part of the birth talent.
    let ray = "char_4117_ray";
    let beast = "token_10034_ray_sndbst";
    own.drop(Token, beast, "HunterBulletBarPluginTalent");
    own.drop(Character, ray, "HunterBulletBarPluginTalent");
    own.change(Character, ray, |own, rows| {
        for row in rows
            .iter_mut()
            .filter(|r| r[1] == "Torappu.Battle.UnitMode")
        {
            for field in ["_attack", "_attackTrigger", "_rangeToShow"] {
                set_field(
                    &own.prefabs.schema,
                    std::slice::from_mut(row),
                    None,
                    field,
                    json!([0, 0]),
                );
            }
        }
    });
    let graft = "token_10069_mcnist_mcgraf";
    // Leave charge_token[finish] in place, isolating the missing effect and S3 actions.
    for (key, skip) in [
        (beast, "ray_sndbst[disappear]"),
        (graft, "mcgraf_s_3_passive"),
    ] {
        own.change(Token, key, |_, rows| {
            for row in rows
                .iter_mut()
                .filter(|r| r[1] == "Torappu.Battle.Abilities.PassiveBuffAbility")
            {
                // PassiveBuffAbility._buffs[].templateKey in the shipped schema.
                row[2][11].as_array_mut().unwrap().retain(|b| b[11] != skip);
            }
        });
    }
    for key in local.into_iter().chain([ray, beast, graft]) {
        let unit = decode_unit(&mut own.prefabs, key);
        // Neither undrawn token has a readable hit mount in the bake.
        if key == local[0] || key == graft {
            unit.animations.fixed[usize::from(crate::entity::MountKind::HIT.0)] =
                Some([[0.; 3]; 2]);
        }
    }
    own.prefabs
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

/// 3054DA8–3054F28: force clears the occupant, not the blacklist or build checks.
#[test]
fn a6_ftxsr_preloads_the_tree_and_its_birth_buff_from_the_settle_template() {
    let own = Shipped::open();
    let name = "enemy_ftxsr[settle]";
    let board = Blackboard::default();
    own.reads_with(vec![wanted(name)], &[], &board, |_, user, templates| {
        let to = crate::parts::node::Subject { own: true };
        templates.read(&[(name, to)], &board, user)?;
        let [(member, _)] = templates.instances.as_slice() else {
            panic!("expected one runtime instance")
        };
        assert_eq!(member.character, "trap_218_fttree");
        assert_eq!((member.phase, member.skill, member.skill_level), (0, 0, 1));
        assert!(templates.read.contains_key("fttree_born[log]"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn tile_spawn_checks_the_ground_and_gives_the_spawned_token_its_side_and_buff() {
    use crate::engine::{BattleController, By, Fp, scheduler::MAIN};
    use crate::entity::BattleSide;
    use crate::stage::{GridPosition, Run};
    use AssetKind::Enemy;
    let mut own = Shipped::open();
    let class = "SpawnTokenOnTileAbility";
    let boss = "enemy_1505_frstar";
    // Keep IceShield's loadable owner and selector; neither donor's whole stage is required.
    let mut copy = |key, flag, fields: &[&'static str]| {
        Shipped::sample(key, &[], |_, _, h| {
            let spawn = h
                .components
                .values()
                .find(|c| short(c.name) == class && c.data.is(flag, 1))
                .unwrap();
            for field in std::iter::once(flag).chain(fields.iter().copied()) {
                own.set(
                    Enemy,
                    boss,
                    (class, field),
                    spawn.data.value(field).unwrap().clone(),
                );
            }
        });
    };
    copy(
        "enemy/enemy_2119_dyshhj",
        "_checkBuildableType",
        &[
            "_tokenToSpawn",
            "_actions",
            "_addBuffsToSpawnedToken",
            "_buffsToToken",
        ],
    );
    copy("enemy/enemy_10136_pycblk", "_specifySide", &["_sideType"]);
    own.set(Enemy, boss, (class, "_tileBlackList"), json!(["tile_wall"]));
    own.set(Enemy, boss, (class, "_forceSpawn"), json!(1));
    decode_unit(&mut own.prefabs, boss);
    let run = Run::load(&own.data, "main_04-10", &own.prefabs, &Default::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[1].clone().unwrap();
    let owner = b
        .spawn_with_route(MAIN, boss, route, &Default::default())
        .unwrap();
    b.on_tick(|_, _| {});
    b.on_tick(|_, _| {});
    let a = b.named_ability(owner, "IceShield").unwrap();
    let board = b.ability(&a).board.clone();
    b.write(Some(&board), "block_duration", BlackboardValue::Number(20.));
    let cast = |b: &mut BattleController, row, col| {
        let at = GridPosition { row, col };
        b.cast_on_tile(&a, at, &b.ability_effects(&a));
        b.bottom(at)
    };
    assert_eq!(cast(&mut b, 3, 3), None); // Unbuildable floor.
    assert_eq!(cast(&mut b, 2, 4), None); // Buildable, but blacklisted.
    let id = cast(&mut b, 3, 4).unwrap();
    assert_eq!(b.character_data(id).member.character, "trap_055_tileblock");
    assert_eq!(b.unit(owner).side, BattleSide::Enemy);
    assert_eq!(b.unit(id).side, BattleSide::Ally);
    let key = "enemy_dyshhj_tile_block_withdraw";
    let buff = b
        .enabled_buffs(id, key, By::Only(Some(owner)))
        .next()
        .expect("spawned token's withdrawal buff");
    assert_eq!(b.buff_ability(buff).unwrap().lock(&b), Some(&a));
    assert_eq!(
        b.unit(id).buffs.state(buff.uid).unwrap().lifetime,
        Fp::from(20)
    );
    let uid = b.instance_uid(id);
    let next = cast(&mut b, 3, 4).unwrap();
    assert_ne!(b.instance_uid(next), uid);
}

#[test]
fn r4_b4_display_and_attack_share_the_shipped_tree_selector() {
    for key in ["token/trap_218_fttree", "token/trap_219_fttreant"] {
        Shipped::sample(key, &[], |_, _, h| {
            let mode = h
                .components
                .values()
                .find(|c| short(c.name) == "UnitMode")
                .unwrap();
            let trigger = mode
                .data
                .get("_attackTrigger")
                .unwrap()
                .trigger(h)
                .unwrap()
                .unwrap();
            let display = mode.data.get("_rangeToShow").unwrap().pointer().unwrap().1;
            let mut searches = Searches::default();
            Faults::read(|f| {
                let t = search::any_trigger(f, h, trigger.path_id)?.set_up(&mut searches);
                let s = search::selector(f, h, Some(display), false)?.set_up(&mut searches);
                assert_eq!(searches.triggers[t.0].selector, Some(s));
                Ok(())
            })
            .unwrap();
        });
    }
}

#[test]
fn a_map_trap_with_a_holder_loads_its_own_still_mesh_skin() {
    let key = "trap_184_vtarsn";
    Log::load(|log| LEVEL_INPUTS.check_operator(log, key)).unwrap();
    let clips = Shipped::clips(key);
    let mesh = clips.mesh().unwrap();
    assert!(mesh.clips.is_empty());
    assert_eq!(mesh.points[&crate::entity::MountKind(5)], [0.; 3]);

    let mut missing = Shipped::open();
    missing.set(
        AssetKind::Token,
        key,
        ("MapDependentTrap", "_defaultSkin"),
        json!("missing_trap_skin"),
    );
    decode_unit(&mut missing.prefabs, key);
    let err = Log::load(|log| {
        missing.prefabs.missing_animation(log, key);
        Ok(())
    })
    .unwrap_err();
    assert!(err.to_string().contains("missing_trap_skin"));
}

/// 2BB4F24: every theme of every trap selects a skin that loads; another theme and `_defaultSkin` change nothing.
#[test]
fn every_theme_of_a_map_trap_selects_a_skin_that_loads() {
    let p = &*LEVEL_INPUTS;
    let skin = |key, theme| p.themed_skin(key, theme);
    let blower = "trap_013_blower";
    assert_eq!(
        skin(blower, Some("ICEGARDEN")),
        Some("skin_blower_blackforest")
    );
    assert_eq!([skin(blower, Some("CAVE")), skin(blower, None)], [None; 2]);
    assert_eq!(skin("trap_057_wpnsts", Some("LATELAN")), None);
    let mut errors = Vec::new();
    let mut seen = 0;
    let keys: Vec<_> = p.records[&AssetKind::Token].keys().cloned().collect();
    for key in keys {
        let Ok(Some(model)) = p.unit(&Log::default(), &key) else {
            continue;
        };
        for (theme, _) in &model.themes {
            if let Some(skin) = p.themed_skin(&key, Some(theme)) {
                seen += 1;
                let own = Log::load(|log| p.dressed(log, &key, skin).map(drop));
                errors.extend(own.err().map(|e| format!("{key} {theme}: {e}")));
            }
        }
    }
    assert!(
        errors.is_empty() && seen > 60,
        "{seen}: {}",
        errors.join("\n")
    );
}

#[test]
fn b6_treant_uses_its_child_mesh_without_a_separate_skin_or_bake() {
    let key = "trap_219_fttreant";
    let p = &*LEVEL_INPUTS;
    Log::load(|log| p.check_operator(log, key)).unwrap();
    let clips = Shipped::clips(key);
    let mesh = clips.mesh().unwrap();
    assert!(mesh.points.contains_key(&crate::entity::MountKind::HIT));
    assert_eq!(&*mesh.clips["Born"].name, "Appear");
    assert!(mesh.timing("Born").is_some());

    let mut changed = Shipped::open();
    changed.drop(AssetKind::Token, key, "MeshAnimator");
    decode_unit(&mut changed.prefabs, key);
    let missing = &changed.prefabs;
    let err = Log::load(|log| missing.check_operator(log, key)).unwrap_err();
    assert!(
        err.to_string()
            .contains("registered character prefab and default skin")
    );
    let err = Log::load(|log| {
        missing.missing_animation(log, key);
        Ok(())
    })
    .unwrap_err();
    assert!(err.to_string().contains("BakeMuzzleData"));
}

#[test]
fn the_scene_controller_has_no_hit_point_unless_the_transform_is_stable() {
    let key = "trap_042_tidectrl";
    let clips = Shipped::clips(key);
    let points = &clips.mesh().unwrap().points;
    assert!(!points.contains_key(&crate::entity::MountKind::HIT));
    assert!(points.contains_key(&crate::entity::MountKind(2)));
    let mut own = Shipped::open();
    own.set(
        AssetKind::Token,
        key,
        ("Act12SideTideCtrlAnimator", "_hitTransformStable"),
        json!(1),
    );
    let changed = decode_unit(&mut own.prefabs, key);
    assert!(changed.animations.has_hit());
}

#[test]
fn b3_rift_missing_mesh_key_has_zero_time_but_a_missing_export_is_unknown() {
    use crate::entity::{Mesh, MeshClip};
    let shipped = Shipped::open();
    let load = |clips: &crate::entity::Clips| {
        shipped.ability_with_clips(
            AssetKind::Skill,
            "sktok_rift",
            "EmptyAnimatedAbility",
            &Blackboard::default(),
            Some(clips),
        )
    };
    let mut clips = Shipped::clips("trap_329_rift");
    assert!(clips.mesh().unwrap().clips.is_empty());
    load(&clips).unwrap();
    let mut mesh = Mesh::default();
    mesh.clips.insert(
        "Skill".into(),
        MeshClip {
            name: "Skill".into(),
            timing: None,
            moves: vec![],
        },
    );
    Arc::make_mut(&mut clips).5 = Some(Arc::new(mesh));
    let error = load(&clips).err().unwrap().to_string();
    assert!(error.contains("_animKey: require a clip"), "{error}");
}

#[test]
fn b6_lrthef_absent_attack_key_is_not_a_missing_bake() {
    let key = "enemy_1426_lrthef";
    let check = |p: &PrefabData| {
        let graph = p.graph(&Log::default(), key).unwrap();
        p.check_modes(key, graph, None)
    };
    let modes = check(&LEVEL_INPUTS);
    assert_eq!(modes.len(), 2);
    assert!(modes.iter().all(Option::is_none), "{modes:?}");
    let unbaked = with_unbaked_key(key, "Attack");
    for mode in check(&unbaked) {
        let why = mode.unwrap().to_string();
        assert!(why.contains("Attack.duration"), "{why}");
    }
}

pub(super) fn with_unbaked_key(key: &str, clip: &str) -> PrefabData {
    let mut own = Shipped::open();
    own.change(AssetKind::Enemy, key, |own, rows| {
        let class = "Torappu.Battle.SingleSpineAnimator";
        let fields = own.prefabs.schema[class].tree[3].as_array().unwrap();
        let i = fields.iter().position(|f| f[1] == "_animations").unwrap();
        let row = rows.iter_mut().find(|r| r[1] == class).unwrap();
        row[2][i]
            .as_array_mut()
            .unwrap()
            .push(json!([clip, clip, 0, "3f800000", 1]));
    });
    decode_unit(&mut own.prefabs, key);
    own.prefabs
}

#[test]
fn b3_lrmm_empty_animator_needs_no_timing_only_for_never_trigger() {
    let key = "enemy_1420_lrmm";
    let check = |p: &PrefabData| {
        let graph = p.graph(&Log::default(), key).unwrap();
        p.check_modes(key, graph, None).remove(0)
    };
    assert!(check(&LEVEL_INPUTS).is_none());
    let mut own = Shipped::open();
    own.change(AssetKind::Enemy, key, |_, rows| {
        let trigger = rows
            .iter_mut()
            .find(|r| r[1] == "Torappu.Battle.NeverTrigger")
            .unwrap();
        trigger[1] = json!("Torappu.Battle.AlwaysTrigger");
    });
    decode_unit(&mut own.prefabs, key);
    let why = check(&own.prefabs).unwrap().to_string();
    assert!(why.contains("require this clip in the skeleton"), "{why}");
}

/// The third mode of phatm2 idles in a queued loop that opens with its marker, and its attack runs on `_preDelay`.
#[test]
fn a_queued_loop_that_opens_with_a_marker_needs_an_attack_without_it() {
    let key = "char_1042_phatm2";
    let refused = |p: &PrefabData| {
        let member = crate::stage::Member {
            card: 0x8000_0003,
            character: key.into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 2,
            skill_level: 7,
            skin: None,
            module: None,
        };
        let input = crate::stage::Input {
            squad: vec![member],
            ..Default::default()
        };
        let data = crate::stage::GameData::open(Path::new("data/gamedata")).unwrap();
        let run = crate::stage::Run::load(&data, "main_01-01", p, &input).unwrap();
        let modes = run.squad[0].combat.modes.iter();
        modes
            .map(|mode| mode.refusal.as_ref().map(|why| why.0.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(refused(&LEVEL_INPUTS), [None, None, None]);
    let mut own = Shipped::open();
    own.change(AssetKind::Character, key, |own, rows| {
        let class = "Torappu.Battle.Abilities.MeleeAttack";
        let fields = own.prefabs.schema[class].tree[3].as_array().unwrap();
        let waits = fields.iter().position(|f| f[1] == "_waitForAttackEvent");
        let attack = rows.iter_mut().find(|r| r[0] == -349624819848431350_i64);
        attack.unwrap()[2][waits.unwrap()] = json!(1);
    });
    decode_unit(&mut own.prefabs, key);
    let modes = refused(&own.prefabs);
    assert_eq!(modes[..2], [None, None]);
    let why = modes[2].as_ref().unwrap();
    assert!(why.contains("_mixSettings"), "{why}");
}

#[test]
fn a_mesh_state_requiring_the_clip_length_refuses_an_unknown_duration() {
    let mut own = Shipped::open();
    let check = |p: &PrefabData, key| {
        let graph = p.graph(&Log::default(), key).unwrap();
        p.check_modes(key, graph, None).remove(0)
    };
    let flame = "trap_021_flame";
    assert!(check(&own.prefabs, flame).is_none());
    own.set(
        AssetKind::Token,
        flame,
        ("Trap", "_useSpecificDeadAnim"),
        json!(1),
    );
    decode_unit(&mut own.prefabs, flame);
    let enemy = "enemy_1007_slime";
    own.set(
        AssetKind::Enemy,
        enemy,
        ("Enemy", "_useSpecificDeadAnim"),
        json!(1),
    );
    decode_unit(&mut own.prefabs, enemy).animations.mesh =
        Shipped::clips_without_legacy("enemy_1236_bouncy")
            .mesh()
            .cloned();
    let canoe = "trap_040_canoe";
    let clips = Shipped::clips(canoe);
    let die = &clips.mesh().unwrap().clips["Die"];
    assert_eq!(die.timing, Some((1. / 30., 1.)));
    assert!(die.moves.is_empty());
    let check_die = |p: &PrefabData| {
        Faults::read(|f| {
            p.fighter(canoe).animations.check(f, "Die", &[]);
            Ok(())
        })
    };
    check_die(&own.prefabs).unwrap();
    own.prefabs.legacy = Arc::default();
    decode_unit(&mut own.prefabs, canoe);
    decode_unit(&mut own.prefabs, flame);
    assert!(
        check_die(&own.prefabs)
            .unwrap_err()
            .iter()
            .any(|(path, _)| path == "Die.duration")
    );
    for (key, state) in [("trap_440_xbalis", "Born"), (flame, "Die"), (enemy, "Die")] {
        let err = check(&own.prefabs, key).expect(key).to_string();
        assert!(err.contains(&format!("data/prefabs/manifest.json: {key}.{state}.duration: require the legacy clip for timing")), "{err}");
    }
}

/// 2BC7A30: the bell's switch targets a recipient, not the bell's own mode graph. Only a unit that it reaches
/// needs the mode.
#[test]
fn bell_aura_refuses_an_unexecutable_recipient_mode() {
    use crate::engine::{BattleController, scheduler::MAIN};
    let mut own = Shipped::open();
    own.change(AssetKind::Enemy, "enemy_1155_dsrobt", |own, record| {
        let attack = record
            .iter_mut()
            .filter(|v| short(v[1].as_str().unwrap()) == "MeleeAttack")
            .nth(1)
            .unwrap();
        set_field(
            &own.prefabs.schema,
            std::slice::from_mut(attack),
            None,
            "_timeMode",
            json!(4),
        );
    });
    decode_unit(&mut own.prefabs, "enemy_1155_dsrobt");
    let run = crate::stage::Run::load(&own.data, "act18d3_ex01", &own.prefabs, &Default::default())
        .unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[2].clone().unwrap();
    let robot = b
        .spawn_with_route(MAIN, "enemy_1155_dsrobt", route, &Default::default())
        .unwrap();
    let Request::Own(buff) = wanted("bell_active_up[aura]") else {
        unreachable!()
    };
    assert!(b.game().unwrap().checked_result().is_ok());
    let to = (robot, Some(robot));
    b.create_buff(to, &buff, Blackboard::default(), None, None);
    let err = b.game().unwrap().checked_result().unwrap_err().to_string();
    let why = "data/prefabs/manifest.json: enemy_1155_dsrobt._modes[1]._combat._timeMode: require a clock from 0 to 3";
    assert!(
        err.starts_with("F0 enemy_1155_dsrobt") && err.contains(why),
        "{err}"
    );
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
pub(super) const CARD_TALENTS: &[(&str, &str, &str)] = &[
    ("Thorn2CardTalent", "character/char_1039_thorn2", "Thorn"),
    (
        "DeckTakeExtraEnemyTalent",
        "character/char_4010_etlchi",
        "ExtraEnemies",
    ),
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
        "BlockedByTargetWithBuffValidator",
        "character/char_4228_closur",
        "BlockerBuff {",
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
    (
        "IsCharacterBlockingValidator",
        "skill/skchr_aglna2_3",
        "Blocking",
    ),
    (
        "TargetBlockModeValidator",
        "skill/skchr_aglna2_3",
        "BlockMode(Walk)",
    ),
    (
        "CharacterSharedBlackboardValueValidator",
        "skill/skchr_aglna2_3",
        "SharedValue { key: \"aglna2_respawn\", value: 0.0, value_key: \"value\"",
    ),
    ("CrossTileRange", "enemy/enemy_2157_shadvr", "Cross {"),
    ("InfiniteLineRange", "skill/skchr_yu_3", "Line {"),
    (
        "CrossTileRangeWithDist",
        "enemy/enemy_10258_dsjccs",
        "distance: Some(Distance",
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
    ("SandboxV3ResTrap", "token/trap_516_xb2wod"),
];
/// What each entry of the two tables becomes.
const BUILT: &[(&str, &str)] = &[
    ("CacheAtkToBBBehaviour", "CacheAtk"),
    ("ScaleAtkScaleViaTimeRatioBehaviour", "TimeScale"),
    ("Act43sideMoveScaleBehaviour", "ShootingScale"),
    ("SummonEnemyBehaviour", "Summon"),
    ("ProjectileTileMarkBehaviour", "Target"),
    ("EnvTileMarkInRangeBehaviour", "Area"),
    ("BounceProjectile", "Bounce"),
    ("HarpoonProjectile", "Harpoon"),
    ("LaserProjectile", "Laser"),
    ("LassoProjectile", "Lasso"),
    ("NetCatcherProjectile", "Net"),
    ("SimpleProjectile", "Simple"),
    ("Thorn2ExtraProjectile", "Extra"),
    ("Thorn2PolygonProjectile", "Polygon"),
    ("PolygonSelectorHitBehaviour", "Selected/Enclosing"),
    ("ProjectileBBIncreaseByTimeBehaviour", "Increase"),
    ("Thorn2S3Renderer", "Shown"),
    ("ScanMovement", "Movement/Scan"),
    ("Svash2ProjectileEffectBehaviour", "Shown"),
    ("FaceProjectileRotationToTargetDirection", "FaceTarget"),
    ("SelectorForScanHitBehaviour", "Scan"),
    ("AdvancedMovement", "Movement/Advanced"),
    ("AdvancedMovementWithOffset", "Movement/WithOffset"),
    ("DistanceSelectorHitBehaviour", "ByDistance"),
    ("GroupedMovement", "Group"),
    ("FarthestPointMovement", "Movement/Farthest"),
    ("ReboundMovement", "Movement/Rebound"),
    ("TargetTileLRFarthestMovement", "Movement/Edges"),
    ("SubProjectileToTileBeforeReachBehaviour", "OnNewTiles"),
    ("NearestHighlandWallBottomMovement", "Movement/WallBottom"),
    ("SectorFarthestPointMovement", "Movement/Sector"),
    ("ConditionalGridStopMovement", "Movement/Conditional"),
    ("ProjectileBBIncreaseByGridBehaviour", "Increase"),
    ("AdvancedMovementWithRandomBodyOffset", "Movement/Advanced"),
    ("AmiyaDefaultMovement", "Movement/Amiya"),
    ("AmiyaS2Movement", "Movement/Amiya"),
    ("BombdMovement", "Movement/Bombd"),
    ("RotateAroundMovement", "Movement/Orbit"),
    ("Hsgma2SlowDownBehaviour", "SlowDown"),
    ("CoolDownAfterHitBehaviour", "Cooldown"),
    ("HarpoonMovement", "Movement/Harpoon"),
    ("NetCatcherMovement", "Movement/NetCatcher"),
    ("SnsantChangeForceBehaviour", "ChangeForce"),
    ("ChangeForceWhenHitTgtBehaviour", "ChangeForceOnHit"),
    ("VortexMultiHitBehaviour", "Vortex"),
    ("SnsantSkill2ProjectileEffectBehaviour", "Shown"),
    ("ChangeStateWithHighlandBehaviour", "Highland"),
    ("ChainLightningHitBehaviour", "Selected/Chain"),
    ("AttachToTarget", "Movement/AttachTo"),
    ("AuraHitBehaviour", "AuraHit"),
    ("SourceRangeSnapshotBehaviour", "Snapshot"),
    ("SourceGraphicFollowBehaviour", "Carries"),
    ("ProjectileReachConditionBehaviour", "Reach"),
    ("StopOnSourceSkillInactiveBehaviour", "WithSkill"),
    ("RespawnProjectileAuraBehaviour", "Respawn"),
    ("BounceHitBehaviour", "Selected/Bounce"),
    ("BouncedAdvancedMovement", "Movement/Bounced"),
    ("BouncedWithParacurveMovement", "Movement/BouncedCurve"),
    ("BrigidS2ParacurveMovement", "Movement/Brigid"),
    ("ChainLightningEffectBehaviour", "Shown"),
    ("EffectBehaviour", "Shown"),
    ("RandomHitEffectBehaviour", "RandomHit"),
    ("HarpoonRenderer", "Shown"),
    ("HitBehaviour", "Hits/Plain"),
    ("ForcerSkill2HitBehaviour", "Forcer"),
    ("ScalableAuraHitBehaviour", "Growing"),
    ("GdglowHitBehaviour", "FunnelHit"),
    ("FunnelHitbehaviour", "FunnelHit"),
    ("MultiFunnelHitBehaviour", "FunnelHit"),
    ("Whitw2S1HitBehaviour", "FunnelHit"),
    ("LaserHitBehaviour", "Laser"),
    ("MultiHitBehaviour", "Hits/Multi"),
    ("ParacurveMovement", "Movement/Paracurve"),
    ("PositionBasedLineRenderer", "Shown"),
    ("ProjectileActionBehaviour", "Adds"),
    ("ScaleableHitBehaviour", "Hits/Scaled"),
    ("PhenxiS2Behaviour", "Phenxi"),
    ("Yato2S2Behaviour", "Extending"),
    ("NarantS2Movement", "Movement/Overshoot"),
    ("NarantS2HitBehaviour", "Hits/Returning"),
    ("NarantS3Movement", "Movement/Boomerang"),
    ("ClemntS2Behaviour", "EdgeStop"),
    ("PeriodicAudioSignalBehaviour", "Shown"),
    ("ScatteredProjectileHitBehaviour", "Selected/Scattered"),
    ("SelectorForceHitBehaviour", "Selected/Force"),
    ("RayS2Behaviour", "Ray"),
    ("SelectorHitBehaviour", "Selected/Plain"),
    ("ShpkgBurstHitBehaviour", "Selected/Burst"),
    ("ShpkgRayHitBehaviour", "Selected/Ray"),
    ("SequenceEffectBehaviour", "Shown"),
    ("StopWithAnimBehaviour", "Shown"),
    ("TileSelectorHitBehaviour", "Selected/Tiles"),
    ("WangStoneHitBehaviour", "StoneHit"),
    ("Thorn2S2AdvancedMovement", "Movement/Thorn2S2"),
    ("TokenRelayAdvancedMovement", "Movement/TokenRelay"),
    ("TokenRelayAudioBehaviour", "Shown"),
    ("TokenRelayEffectBehaviour", "Shown"),
    ("TriggerAudioSignalBehaviour", "Shown"),
];

/// What the classes of P6 leave out of these: parts, nodes and selectors.
const LATER: [(&str, &[&str]); 1] = [("projectile_enemy_bdguad", &["BoomerHitBehaviour"])];

/// No shipped projectile uses PullHitTargetBehaviour yet: see [`the_two_that_pull_are_read_with_the_fields_of_a_link`].
const PULLS: [&str; 1] = ["PullHitTargetBehaviour"];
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
        let schema = Arc::make_mut(&mut own.prefabs.schema);
        schema.insert(to.into(), Type { mono: true, tree });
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
    add(&mut own, &lasso, &whole("NetCatcherProjectile"), end, &net);
    let pulls = [
        ("float", "_pullSourceOffset", real(0.5)),
        ("float", "_pullDuration", real(3.)),
    ];
    let empty = whole("EmptyAbility");
    let part = whole(&format!("Projectiles.{}", PULLS[0]));
    add(&mut own, &empty, &part, 4, &pulls);
    own.change(SHOT, key, |_, record| {
        let at = record.iter().position(|part| part[1] == lasso).unwrap();
        record[at][1] = json!(whole("NetCatcherProjectile"));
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
    Shipped::sample(key, &[], |_, _, h| {
        let trigger = Faults::read(|f| super::search::any_trigger(f, h, path)).unwrap();
        read = Some(trigger.set_up(searches));
    });
    read.unwrap()
}

/// Every component on the root is in the list, in its order, and every entry of the two tables is among them.
#[test]
fn every_class_and_part_of_a_projectile_comes_out_of_a_shipped_prefab() {
    let entries = PROJECTILES.iter().map(|(name, _)| *name);
    // A movement controller is read via GroupedMovement and the curves via the movement beside them, not attached as
    // a behaviour.
    let parts = PROJECTILE_PARTS.iter().filter_map(|(name, part)| {
        use crate::parts::projectile::read::ShotPart::{
            Curves, StageSwitch, TargetSwitch, TileSwitch, TimeSwitch,
        };
        let beside = matches!(
            part,
            TimeSwitch | TargetSwitch | TileSwitch | StageSwitch | Curves
        );
        // It only is a child of the group of char_1038_whitw2: see parts::ability::tests::whitw2.
        (!beside && *name != "HoveringInPlaceMovement").then_some(*name)
    });
    let mut own = Shipped::open();
    let known = |name: &&str| *name != NEW && !PULLS.contains(name);
    let entries: BTreeSet<_> = entries.chain(parts).filter(known).collect();
    let built_entries = BUILT.iter().map(|(name, _)| *name);
    assert_eq!(entries, built_entries.collect());
    let keys = [
        "projectile_amiya_logic",
        "projectile_amiya_s2_logic",
        "projectile_bombd",
        "projectile_chr_dminon_dead",
        "projectile_char_leizi2_s3_logic",
        "projectile_chr_orchd2_s1",
        "projectile_chr_orchd2_s3",
        "projectile_chr_orchd2_t",
        "projectile_chr_roland",
        "projectile_snsant_s2",
        "projectile_chr_cetsyr_talent",
        "projectile_chr_hsgma2_s2",
        "projectile_amgoat_s2",
        "projectile_chr_acdrop_s2",
        "projectile_chr_veen_s3",
        "projectile_dmage",
        "projectile_chr_svash2_s3",
        "projectile_leizi",
        "projectile_chr_lemuen_s2",
        "projectile_portlexi",
        "projectile_chr_wang_stone1_logic",
        "projectile_angel",
        "projectile_chr_archet_s1",
        "projectile_chr_archet_s1_2",
        "projectile_chr_archet_s2",
        "projectile_chr_bobb_s2",
        "projectile_chr_chyue_s_3",
        "projectile_chr_cqbw_s3",
        "projectile_chr_hdbell_s2_logic",
        "projectile_chr_ines_guard_back",
        "projectile_chr_lemuen_s3_attack",
        "projectile_chr_lumen_s1",
        "projectile_chr_melnte_s2",
        "projectile_chr_aigis_s2_1_logic",
        "projectile_chr_ash_s3_logic",
        "projectile_chr_glady_s1_logic",
        "projectile_chr_glady_s3_2",
        "projectile_chr_brigid_s1_logic",
        "projectile_chr_brigid_s2_logic",
        "projectile_chr_ray_s2_logic",
        "projectile_chr_phenxi_s2",
        "projectile_chr_yato2_s3_logic",
        "projectile_chr_narant_s2_logic",
        "projectile_chr_narant_s3_logic",
        "projectile_chr_clemnt_s2_lr",
        "projectile_chr_clemnt_s3",
        "projectile_chr_rosmon_after_shock",
        "projectile_chr_rosmon_s1",
        "projectile_chr_thorn2_s2_logic",
        "projectile_chr_thorn2_e003_s1",
        "projectile_chr_thorn2_s3",
        "projectile_chr_thorn2_s3_polygon",
        "projectile_chr_yukari_s1",
        "projectile_chr_whitw2_funnel_s1_1",
        "projectile_chr_forcer_s2",
        "projectile_chr_gdglow_funnel_s1_1",
        "projectile_chr_cammou_funnel_s2",
        "projectile_chr_tmslot_funnel_s2_1_logic",
        "projectile_chr_yukari_s1_final",
        "projectile_crossbow",
        "projectile_enemy_catapt",
        "projectile_enemy_csbln",
        "projectile_enemy_crgun",
        "projectile_chr_electric_shock",
        "projectile_enemy_dmech_charge",
        "projectile_enemy_hymhr_2",
        "projectile_enemy_martyr_scan",
        "projectile_enemy_murad",
        "projectile_fcanon",
        "projectile_enemy_bolicp",
        "projectile_enemy_bolicp_2",
        "projectile_enemy_shchmr_fire",
        "projectile_enemy_shpkg_2",
        "projectile_enemy_shpkg_3",
        "projectile_enemy_shchmr_fire_damage",
        "projectile_frstar_s1",
        "projectile_rdrepair",
        "projectile_toolgun",
        "projectile_trap_acarm076",
        "projectile_yuki_s2",
        "projectile_chr_aglna2_s2_fly",
        "projectile_chr_aglna2_s3_aura",
        "projectile_rope_s1",
        "projectile_snsant_s1",
        "projectile_chr_chen2_s2",
        "projectile_chr_chen3_s3",
        "projectile_chr_lemuen_s3",
        "projectile_enemy_dyyysg_fish",
        "projectile_enemy_fthlgj_burn",
        "projectile_enemy_fthlgj_s3_main_lstart",
        "projectile_enemy_lrwzrd_up",
        "projectile_enemy_sfsui_s3_ray",
        "projectile_enemy_stmkgt_s",
    ];
    // Its box also turns to the camera, which is not modelled.
    own.set(
        SHOT,
        "projectile_chr_aglna2_s2_fly",
        ("AdvancedMovement", "_freezeRotationXY"),
        json!(1),
    );
    let mut left = entries;
    for key in keys.into_iter().chain(LATER.iter().map(|r| r.0)) {
        let later = LATER.iter().find(|(own, _)| *own == key);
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
        let projectile = record
            .iter()
            .find(|r| r[1].as_str().unwrap().ends_with("Projectile"))
            .unwrap();
        let node = &own.prefabs.schema[projectile[1].as_str().unwrap()].tree;
        let fields = PrefabData::fields(node, &projectile[2]);
        let children = fields["_containsChildrenBehaviours"] == 1;
        let mut expected = Vec::new();
        let mut names = Vec::new();
        for object in record
            .iter()
            .filter(|part| children || part[2][0][1] == *root)
        {
            let class = object[1].as_str().unwrap();
            let name = short(class);
            let is_part = class.starts_with("Torappu.Battle.Projectiles.")
                && name != "FuncCurveMovementData"
                || name == "ProjectileTileMarkBehaviour"
                || name == "CacheAtkToBBBehaviour"
                || name == "ScaleAtkScaleViaTimeRatioBehaviour";
            if is_part || name.ends_with("Projectile") {
                let entry = BUILT.iter().find(|(own, _)| *own == name);
                let (_, becomes) = entry.unwrap_or_else(|| panic!("{key}: {name}"));
                names.push(name);
                expected.push(*becomes);
                left.remove(name);
            }
        }
        let actual = std::iter::once(data.name).chain(data.parts.iter().map(|(name, _)| *name));
        assert_eq!(actual.collect::<Vec<_>>(), names, "{key}");
        let parts = data.parts.iter().map(|(_, part)| built(part));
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
        let schema = Arc::make_mut(&mut own.prefabs.schema);
        let class = schema.remove(&old).unwrap();
        schema.insert(new.clone(), class);
        own.change(SHOT, key, |_, record| {
            let part = record.iter_mut().find(|part| part[1] == *old);
            part.unwrap()[1] = json!(new);
        });
    };
    let mut other = Shipped::open();
    other.replace(SHOT, key, own.record(key).to_owned());
    rename(&mut own, NEW);
    assert_eq!(
        format!("{:?}", own.projectile(key).unwrap().parts),
        before.replace("\"HitBehaviour\"", &format!("{NEW:?}"))
    );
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
fn a0_only_an_unshared_selector_lender_ignores_how_it_shoots() {
    let own = Shipped::open();
    let p = &own.prefabs;
    for (kind, key, name) in [
        (AssetKind::Token, "trap_148_amblls", "DamageAmy"),
        (AssetKind::Enemy, "enemy_1559_vtlionk", "s2range"),
        (AssetKind::Enemy, "enemy_9032_aclionk", "s2range"),
    ] {
        let log = Log::default();
        let record = p.value(&log, kind, key).unwrap().unwrap();
        let graph = p.graph(&log, key).unwrap();
        let read = |record: &Value| {
            let board = Blackboard::default();
            own.reads(&[record], &board, |f, user, templates| {
                p.with_hierarchy(user.log, record, |h| {
                    let (&index, _) = h
                        .components
                        .iter()
                        .find(|(_, c)| {
                            h.nodes[c.owner].name == name && short(c.name) == "RangedAttack"
                        })
                        .unwrap();
                    let mut parts = Components::unit(h, graph);
                    let mut src = Sources {
                        hierarchy: h,
                        searches: &mut Searches::default(),
                        prefabs: p,
                        board: &board,
                        user,
                        templates: Some(templates),
                        clips: None,
                        hooks: &[],
                        skill: None,
                    };
                    let id = parts.read(f, &mut src, index)?;
                    let spec = &parts.specs[id.0];
                    assert_eq!(&*spec.meta.name, name);
                    assert!(spec.selector.is_some());
                    Ok(spec.path)
                })
            })
        };
        let mut waits = record.clone();
        let class = Some("RangedAttack");
        for part in waits.as_array_mut().unwrap() {
            if short(part[1].as_str().unwrap()) == "RangedAttack" {
                let part = std::slice::from_mut(part);
                set_field(
                    &p.schema,
                    part,
                    class,
                    "_waitForProjectileInvalid",
                    json!(1),
                );
            }
        }
        let id = read(&waits).unwrap();
        let mut shared = waits;
        set_field(
            &p.schema,
            shared.as_array_mut().unwrap(),
            None,
            "_attack",
            json!([0, id]),
        );
        let why = read(&shared).unwrap_err().to_string();
        assert!(why.contains("_waitForProjectileInvalid"), "{why}");
    }
}

#[test]
fn a0_only_an_attack_that_never_starts_ignores_how_it_shoots() {
    let key = "enemy_1285_sgwlf";
    let why = |p: &PrefabData| {
        let log = Log::default();
        let graph = p.graph(&log, key).unwrap();
        let mut modes = p.check_modes(key, graph, None);
        modes.remove(0).map(|why| why.to_string())
    };
    let waits = || {
        let mut own = Shipped::open();
        let field = ("RangedAttack", "_waitForProjectileInvalid");
        own.set(AssetKind::Enemy, key, field, json!(1));
        own
    };
    let mut own = waits();
    decode_unit(&mut own.prefabs, key);
    assert_eq!(why(&own.prefabs), None);

    // Any other trigger can start it.
    let mut own = waits();
    own.change(AssetKind::Enemy, key, |_, rows| {
        let mut rows = rows.iter_mut();
        let trigger = rows.find(|r| r[1] == "Torappu.Battle.NeverTrigger");
        trigger.unwrap()[1] = json!("Torappu.Battle.AlwaysTrigger");
    });
    decode_unit(&mut own.prefabs, key);
    let text = why(&own.prefabs).unwrap();
    let field = "_attack._waitForProjectileInvalid";
    assert!(text.contains(field), "{text}");

    // The combat slot starts it without the trigger.
    let mut own = waits();
    own.change(AssetKind::Enemy, key, |own, rows| {
        let class = "Torappu.Battle.Abilities.RangedAttack";
        let attack = rows.iter().find(|r| r[1] == class).unwrap()[0].clone();
        let to = json!([0, attack]);
        set_field(&own.prefabs.schema, rows, Some("UnitMode"), "_combat", to);
    });
    decode_unit(&mut own.prefabs, key);
    let text = why(&own.prefabs).unwrap();
    assert!(text.contains("_waitForProjectileInvalid"), "{text}");
}

#[test]
fn a0_only_a_casting_node_makes_a_named_attack_fire() {
    let own = Shipped::open();
    let casts = |kind, key| {
        let record = own.prefabs.value(&Log::default(), kind, key).unwrap();
        own.reads(&[record.unwrap()], &Blackboard::default(), |_, _, t| {
            Ok(t.casts("Attack"))
        })
        .unwrap()
    };
    assert!(casts(AssetKind::Skill, "sktok_bqmlee"));
    assert!(!casts(AssetKind::Enemy, "enemy_1285_sgwlf"));
}

#[test]
fn a0_draw_free_tile_and_delayed_projectile_effects() {
    let mut own = Shipped::open();
    let from = (
        AssetKind::Character,
        "char_2025_shu",
        "AttachListenerToTileAbility",
    );
    // DoFarm is the second listener; its settings are unchanged.
    own.drop(from.0, from.1, from.2);
    own.ability(from.0, from.1, from.2).unwrap();
    own.change(from.0, from.1, |_, rows| {
        let setting = rows
            .iter_mut()
            .flat_map(|r| r[2].as_array_mut().unwrap())
            .find(|v| v[0][0] == "shu_talent_buff_01")
            .unwrap();
        setting[0][0] = json!("missing_shu_effect");
    });
    let why = own
        .ability(from.0, from.1, from.2)
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains("missing_shu_effect"), "{why}");

    let key = "projectile_chr_tocka_t2";
    let unverified = |own: &Shipped| {
        let board = Blackboard::default();
        own.reads(&[], &board, |f, user, t| {
            for shot in [key, "projectile_chr_logos_t"] {
                own.prefabs.projectile(
                    f,
                    shot,
                    Launcher {
                        board: &board,
                        user,
                        templates: Some(t),
                        within: None,
                    },
                )?;
            }
            assert!(t.delays.delayed);
            Ok(t.delays
                .unverified
                .iter()
                .any(|(_, path)| path.contains(key)))
        })
        .unwrap()
    };
    assert!(!unverified(&own));
    own.set(
        AssetKind::Projectile,
        key,
        ("SimpleProjectile", "_mainEffect"),
        json!("marcil_skill_03_range_01"),
    );
    assert!(unverified(&own));
}

#[test]
fn a_delayed_main_effect_requires_draw_free_actions() {
    let mut own = Shipped::open();
    let shot = "projectile_chr_logos_t";
    own.projectile(shot).unwrap();
    for key in ["marcil_skill_03_range_01", "not_indexed"] {
        own.set(
            AssetKind::Projectile,
            shot,
            ("SimpleProjectile", "_mainEffect"),
            json!(key),
        );
        let (path, _) = refused(own.projectile(shot));
        assert!(
            path.contains(key) && path.contains("_randomDelayToBorn"),
            "{path}"
        );
    }
}

#[test]
fn the_abilities_for_projectiles_come_out_of_shipped_prefabs() {
    let mut own = Shipped::open();
    // A neighbour that comes with P6.
    let logos = AssetKind::Character;
    let thorn = "thorn2_equip_1_1_p1";
    // Its buff still requires FilterAbilityFamily and InterruptAbility.
    own.drop(logos, "char_4133_logos", "BuffDuringCastingFixed");
    for (kind, key, class, found) in [
        (
            AssetKind::Enemy,
            "enemy_1431_lrmzrd",
            "RangedAttackWithProjectilesRotatingAround",
            "class: Rotating {",
        ),
        (
            AssetKind::Skill,
            "skchr_chyue_3",
            "RangedAttack",
            "class: Ranged { base: BasicAttack",
        ),
        (
            AssetKind::Skill,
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
            AssetKind::Skill,
            "skchr_logos_3",
            "ProjectileAuraAbility",
            "class: ProjectileAura(Check { graphic_exclude: false, side: 2,",
        ),
        (
            AssetKind::Skill,
            "skchr_logos_3",
            "ProjectileAuraAbility",
            "behaviours: [MoveScale(1.0)]",
        ),
        (
            AssetKind::Skill,
            "skchr_yu_3",
            "ProjectileAuraAbility",
            "behaviours: [ProbEliminate { on_enter: true }]",
        ),
        // Its ProjectileValidator asks for an ALCHEMY_UNIT.
        (
            logos,
            thorn,
            "ProjectileAuraAbility",
            "behaviours: [AuraBuff(",
        ),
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
fn b1_projectile_effect_hook_requires_a_proven_empty_launcher_skin() {
    let mut own = Shipped::open();
    let key = "projectile_chr_oxi_s_3_heatwave";
    // Isolate the actual effect from the per-target list on the same projectile.
    own.change(AssetKind::Projectile, key, |_, rows| {
        let actions = &mut rows[7][2][5][0];
        let mut list: Vec<Value> = serde_json::from_str(actions.as_str().unwrap()).unwrap();
        assert_eq!(list[0]["_hookProjectileEffectReplacePairs"], true);
        list.truncate(1);
        *actions = json!(serde_json::to_string(&list).unwrap());
    });
    let name = "oxi_s_3_wave";
    let board = Blackboard::default();
    let read = |unit, owned| {
        own.reads_with(vec![wanted(name)], &[], &board, |_, user, templates| {
            templates.no_effect_pairs = own.prefabs.fighter(unit).no_effect_pairs;
            let to = crate::parts::node::Subject { own: owned };
            templates.read(&[(name, to)], &board, user)?;
            assert!(templates.shots.contains_key(key));
            Ok(())
        })
    };
    read("char_4247_oxi", true).unwrap();
    for (unit, owned) in [("char_194_leto", true), ("char_4247_oxi", false)] {
        let error = read(unit, owned).unwrap_err().to_string();
        assert!(
            error.contains("_hookProjectileEffectReplacePairs"),
            "{error}"
        );
    }
    // Unmodified shipped heatwave loads end-to-end (ForEachTargetInRange + CheckSourceInHitRange + FilterEPBreakRecoveryType + nested cached atk).
    let full = Shipped::open();
    full.reads_with(vec![wanted(name)], &[], &board, |_, user, templates| {
        templates.no_effect_pairs = full.prefabs.fighter("char_4247_oxi").no_effect_pairs;
        let to = crate::parts::node::Subject { own: true };
        templates.read(&[(name, to)], &board, user)?;
        assert!(templates.shots.contains_key(key));
        Ok(())
    })
    .unwrap();
}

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
    Shipped::sample("enemy/enemy_10028_vtswd", changes, |_, _, h| {
        let id = -2194919829962096393_i64;
        let c = &h.components[&h.ids[&id]];
        validator =
            Some(Faults::read(|f| ability::read_validator(f, h, c, &mut Vec::new())).unwrap());
    });
    validator.unwrap()
}
pub(crate) fn marbles_talent() -> Arc<dyn crate::entity::TalentClass> {
    let mut class = None;
    Shipped::sample("enemy/enemy_10111_ymgpck", &[], |_, _, h| {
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
    });
    class.unwrap()
}
pub(crate) fn enemy_class(key: &str) -> Arc<dyn crate::engine::UnitClass> {
    let mut class = None;
    Shipped::sample(key, &[], |_, _, h| {
        class = h.components.values().find_map(|c| match &c.kind {
            Kind::Enemy(unit) if c.owner == 0 => Some(unit.class.as_ref().unwrap().clone()),
            _ => None,
        });
    });
    class.unwrap()
}
pub(crate) fn stack_selector() -> Arc<dyn crate::engine::SelectorClass> {
    let mut class = None;
    Shipped::sample(
        "enemy/enemy_10193_ubhh",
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
    key: &str,
    id: i64,
    searches: &mut crate::entity::Searches,
) -> crate::entity::SelectorId {
    let mut slot = None;
    Shipped::sample(key, &[], |_, _, h| {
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
        ("SetCharacterDontOccupyDeployCntFlag", "morgan_t_2"),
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
    let requests = rows.iter().map(|(_, key)| wanted(key)).collect();
    own.reads_with(requests, &[], &board, |_, user, templates| {
        let mut errors = Vec::new();
        for (name, key) in rows {
            let node = pick(&raw[key], name).unwrap_or_else(|| panic!("{key} {name}"));
            let one = Value::Array(vec![node.clone()]);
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
        own.replace(SHOT, second, text);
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

#[test]
fn aura_boxes_require_the_bound_selector_on_the_same_body() {
    let mut own = Shipped::open();
    let (kind, key) = (AssetKind::Character, "char_101_sora");
    let original = own.text(kind, key).to_owned();
    let read = |own: &Shipped| own.ability(kind, key, "AuraAbility");
    let loaded = read(&own).unwrap();
    let aura = loaded.specs.last().unwrap();
    let selector = &loaded.searches.selectors[aura.selector.unwrap().0];
    let own_range = aura.range.unwrap();
    assert_ne!(own_range, selector.range.unwrap());
    assert_eq!(loaded.searches.paths.0[own_range.0], aura.path.into());

    // The other Heal mode has an identical selector, but its boxes belong to another body.
    for path in [0, 6803305626833202713i64] {
        own.set(kind, key, ("AuraAbility", "_selector"), json!([0, path]));
        let loaded = read(&own).unwrap();
        let aura = loaded.specs.last().unwrap();
        let range = aura.range.unwrap().0;
        assert_eq!(loaded.searches.paths.0[range], aura.path.into());
        assert_eq!(loaded.searches.ranges[range].solid, None);
    }

    // Components of the first Heal and its Trigger in char_101_sora.
    let (aura, trigger, transform, boxes, selector, never) = (17, 19, 20, 21, 22, 23);
    for (index, field, value, rejected) in [
        (trigger, 4, json!(false), "m_IsActive"),
        // An eighth of a turn about z.
        (
            transform,
            1,
            json!(["00000000", "00000000", "3ec3ef15", "3f6c835e"]),
            "m_LocalRotation",
        ),
        (boxes, 1, json!(0), "m_Enabled"),
        (selector, 1, json!(0), "m_Enabled"),
        (aura, 4, json!([0, 4746009314981391897i64]), "_selector"),
    ] {
        own.replace(kind, key, original.clone());
        own.change(kind, key, |_, record| record[index][2][field] = value);
        let why = read(&own).err().unwrap().to_string();
        assert!(why.contains(rejected), "{why}");
    }
    // The boxes are components of that object (2A942E8), so its whole matrix places them (Unity 56E99C).
    let shape = |center, size| Shape::Box { center, size };
    for (field, value, placed) in [
        (
            1,
            json!(["3f800000", "00000000", "00000000", "00000000"]),
            shape((1., -2.), (1., 3.)),
        ),
        (
            2,
            json!(["3f800000", "00000000", "00000000"]),
            shape((2., 2.), (1., 3.)),
        ),
        (
            3,
            json!(["40000000", "3f800000", "3f800000"]),
            shape((2., 2.), (2., 3.)),
        ),
    ] {
        own.replace(kind, key, original.clone());
        own.change(kind, key, |_, record| {
            record[transform][2][field] = value;
        });
        let loaded = read(&own).unwrap();
        let aura = loaded.specs.last().unwrap();
        let selector = &loaded.searches.selectors[aura.selector.unwrap().0];
        let range = selector.range.unwrap().0;
        let frames = loaded.searches.ranges[range].frames.as_deref().unwrap();
        for (frame, _) in frames {
            assert_eq!(shape((1., 2.), (1., 3.)).in_frame(*frame), placed);
        }
    }
    let circle: Value = serde_json::from_str(own.text(AssetKind::Skill, "sktok_larva")).unwrap();
    for (extra, rejected) in [(None, "range"), (Some(&circle[12]), "Collider2D")] {
        own.replace(kind, key, original.clone());
        own.change(kind, key, |_, record| {
            // Replace NeverTrigger with another range or a serialized circle on Trigger.
            let mut part = extra.unwrap_or(&record[boxes]).clone();
            part[0] = record[never][0].clone();
            part[2][0] = record[never][2][0].clone();
            record[never] = part;
        });
        let why = read(&own).err().unwrap().to_string();
        assert!(why.contains(rejected), "{why}");
    }
}

#[test]
fn aura_keeps_its_static_solid_and_ignores_unreset_child_boxes() {
    let own = Shipped::open();
    let load = |key| own.ability(AssetKind::Skill, key, "AuraAbility").unwrap();
    let loaded = load("sktok_larva");
    let aura = loaded.specs.last().unwrap();
    let selector = &loaded.searches.selectors[aura.selector.unwrap().0];
    // The circle that its selector sizes (2A9BA08) is the one that stops others.
    let solid = aura.range.unwrap();
    assert_eq!(selector.range, Some(solid));
    assert_eq!(loaded.searches.ranges[solid.0].solid, Some(12));

    let loaded = load("sktok_dancdol");
    assert_eq!(loaded.specs.last().unwrap().selector, None);
    assert_eq!(loaded.searches.paths.0, [3733418431832988839_i64.into()]);
}

/// 3071D04: what an enemy has that is no trigger belongs to its body or to an aura, which has no material.
#[test]
fn a_solid_collider_of_an_enemy_is_of_its_body_or_of_an_aura() {
    const KEY: &str = "enemy_1524_bldkgt";
    let check = |edit: &dyn Fn(&mut Shipped)| {
        let mut own = Shipped::open();
        edit(&mut own);
        decode_unit(&mut own.prefabs, KEY);
        let checked = Log::load(|log| own.prefabs.check_unit(log, KEY));
        checked.map_err(|why| why.to_string())
    };
    check(&|_| ()).unwrap();
    let why = check(&|own| {
        own.change(AssetKind::Enemy, KEY, |_, record| {
            let solid = |c: &&mut Value| c[1] == "CircleCollider2D" && c[2][4] == false;
            record.iter_mut().find(solid).unwrap()[2][3] = json!([0, 5]);
        })
    });
    let why = why.unwrap_err();
    assert!(
        why.contains("CircleCollider2D.m_Material: require none"),
        "{why}"
    );
    let why = check(&|own| own.drop(AssetKind::Enemy, KEY, "AuraAbility")).unwrap_err();
    assert!(why.contains("CircleCollider2D.m_IsTrigger"), "{why}");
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
fn a_body_turns_to_the_camera_if_that_moves_a_collider() {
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
    assert!(turns(&own).contains("turns: Some(Camera)"));
    own.set(
        SHOT,
        key,
        ("AdvancedMovement", "_exactMatchCameraForward"),
        json!(1),
    );
    assert!(turns(&own).contains("turns: Some(Exact)"));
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
        found.unwrap().templates.contains_key("amgoat_s_2")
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
