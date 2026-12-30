//! What the tables of enemies read of the shipped prefabs.
use crate::parts::unit::{UNITS, UnitKind};
use crate::parts::{ENEMY_SKILL_BEHAVIOURS, ENEMY_SKILLS, MOVE_CONTROLLERS, STILL_ANIMATORS};
use crate::read::{Field, Log, Rows};
use crate::stage::map::MotionMode;
use crate::stage::{GameData, PrefabData};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// SeparateMoveController is exercised separately while ArkDexEnemy is refused (2B57C50).
const OF_OTHER_UNITS: [&str; 2] = ["MarblesLikeEnemy", "SeparateMoveController"];

/// Every class of the tables that only enemies use is read from a shipped prefab, with all that its unit has at
/// its root. The abilities and the nodes beside it are another question, which `GameData::load_enemy` answers.
#[test]
fn each_registered_class_of_enemies_is_read_from_a_shipped_prefab() {
    let prefabs = &PrefabData::open(Path::new("prefab_data")).unwrap();
    let units = UNITS.iter().filter(|(_, kind, _)| *kind == UnitKind::Enemy);
    let mut of_units: BTreeSet<&str> = units
        .map(|(name, ..)| name.rsplit('.').next().unwrap())
        .collect();
    of_units.extend(MOVE_CONTROLLERS.iter().map(|(name, _)| *name));
    of_units.extend(STILL_ANIMATORS.iter().map(|(name, _)| *name));
    of_units.insert("EntityLocateRange");
    let mut of_skills: BTreeSet<&str> = ENEMY_SKILLS.iter().map(|(name, _)| *name).collect();
    of_skills.extend(ENEMY_SKILL_BEHAVIOURS.iter().map(|(name, _)| *name));
    let of_talents = BTreeSet::from([
        "EnergyHudPluginTalent",
        "FootBallHudPluginTalent",
        "HlslpSpHudPluginTalent",
        "LpeoplFearHudPluginTalent",
    ]);
    let mut read: BTreeMap<&str, (Option<&str>, usize, usize)> = BTreeMap::new();
    let material = |key| {
        let enemy = prefabs.enemy(&Log::default(), key).unwrap();
        let value = enemy.body.solid.unwrap().material;
        (value.friction, value.bounce)
    };
    assert_eq!(material("enemy_1236_bouncy_3"), (0., 1.));
    assert_eq!(material("enemy_1236_bouncy"), (0.4, 0.));
    for key in [
        "enemy_19001_akshep",
        "enemy_19002_akspsp",
        "enemy_19003_akbudy",
        "enemy_19011_akdog",
        "enemy_19013_akslm",
        "enemy_19058_akdrgn",
        "enemy_7501_rmhslm",
        "enemy_10001_trslim",
        "enemy_10059_cjgfod",
        "enemy_10092_hlslp",
        "enemy_3005_lpeopl",
        "enemy_1245_ltseal",
        "enemy_1353_esabr",
        "enemy_1521_dslily",
        "enemy_1526_sfsui",
        "enemy_4015_musucr",
        "enemy_1334_ristar",
        "enemy_10111_ymgpck",
        "enemy_9027_acfnca",
        "enemy_5010_catrdg",
        "enemy_1370_bmbcar2",
        "enemy_10102_crblt",
        "enemy_4014_mugnfu",
        "enemy_5601_entlec",
        "enemy_15001_dqsmwa",
        "enemy_15002_dqwing",
        "enemy_15003_dqltsw",
        "enemy_15007_dqbear",
        "enemy_15035_dqbone",
        "enemy_15058_dqtank",
        "enemy_1514_smephi",
        "enemy_1531_bbrain",
        "enemy_1272_nhtank",
        "enemy_10009_sggem",
        "enemy_1236_bouncy",
        "enemy_1236_bouncy_3",
    ] {
        let record = prefabs.enemy_record(key).unwrap();
        let verdicts = [
            (&of_units, prefabs.enemy(&Log::default(), key).is_ok()),
            (
                &of_skills,
                prefabs.enemy_skills(key).iter().all(|own| own.is_ok()),
            ),
            (
                &of_talents,
                prefabs.talents(key).iter().all(|own| own.is_ok()),
            ),
        ];
        for (names, whole) in verdicts {
            for name in names {
                if [".", "\""]
                    .iter()
                    .any(|from| record.contains(&format!("{from}{name}\"")))
                {
                    let row = read.entry(name).or_default();
                    row.0 = row.0.or(whole.then_some(key));
                    row.1 += usize::from(whole);
                    row.2 += 1;
                }
            }
        }
    }
    for (name, (first, whole, all)) in &read {
        println!("{name}: {whole} of {all} prefabs, the first {first:?}");
    }
    let all = of_units.iter().chain(&of_skills).chain(&of_talents);
    let none = all.filter(|name| read.get(*name).is_none_or(|row| row.0.is_none()));
    let none: Vec<_> = none.copied().collect();
    // The shared animator table also serves devices (trap_207_mufrwl, trap_409_xbwood, trap_444_xbexbi).
    // No enemy declares this class; an enemy that declared it but failed to load would be a regression.
    let devices = ["MeshChangeableAnimator", "Act12SideTideCtrlAnimator"];
    assert!(devices.iter().all(|key| !read.contains_key(key)));
    let mut expected = [&OF_OTHER_UNITS[..], &devices].concat();
    expected.sort_unstable();
    let mut none = none;
    none.sort_unstable();
    assert_eq!(none, expected);
}

#[test]
fn shipped_inline_enemies_and_null_skill_key() {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let file = Path::new("data/levels/activities/act23side/level_act23side_01.json");
    Log::load(|log| {
        let level = log.json(file)?;
        let f = |key: &str| Field::root(log, file, &level[key]);
        let entries = data.enemy_entries(&prefabs, &f("enemyDbRefs"), Some(f("enemies")))?;
        assert!(entries.position("enemy_1297_ymflag").is_some());
        assert!(entries.position("enemy_1302_ymtro_2").is_some());
        for id in ["enemy_10101_crgun", "enemy_10101_crgun_2"] {
            let row = data.enemy_parameters(log, id, 0)?;
            assert!(row.parameters.skills.iter().any(|s| s.prefab_key == "biu"));
        }
        Ok(())
    })
    .unwrap();
}

/// What no layer defines is as EnemyData..ctor 442F958 leaves it, and an enemy holds one charge of SP
/// (SpData.CreateFrom 452BE40).
#[test]
fn an_enemy_has_the_defaults_of_the_original() {
    let data = GameData::open(Path::new("data")).unwrap();
    let log = Log::default();
    let of = |id| data.enemy_layers(&log, id, 0).unwrap().merge(id).unwrap();
    // Its lifePointReduce is undefined with the value 0 beside it.
    assert_eq!(of("enemy_10072_mpprhd").life_reduction, 1);
    // Neither motion nor applyWay nor either radius is defined.
    let gem = of("enemy_10009_sggem");
    assert_eq!(gem.motion, MotionMode::Walk);
    assert_eq!((gem.way, gem.range_radius), (1, -1.));
    assert_eq!(of("enemy_10002_trtrsl").view_radius, -1.);
    let sp = of("enemy_10023_vtsnky").sp.unwrap();
    assert_eq!(
        (sp.sp_type, sp.max_charge_time, sp.cost, sp.initial),
        (2, 1, 3, 0)
    );
}

/// 27BCC84: isolate the shipped SP rows from the enemies' skills, then tick the spawned unit.
#[test]
fn enemy_time_increment_sets_the_panel_and_the_clock() {
    use crate::engine::{Attribute, BattleController, Fp, scheduler::MAIN};
    use crate::stage::{
        BattleInput, Input, Run, SpSource, StoryState, prefab::shipped::LEVEL_INPUTS,
    };
    let mut data = GameData::open(Path::new("data")).unwrap();
    let slime = "enemy_1007_slime";
    let mut rows = data.enemies.get(slime).unwrap().clone();
    let sp = |key| data.enemies.get(key).unwrap()[0]["enemyData"]["spData"].clone();
    let cases = [
        sp("enemy_1366_dcolle"),
        sp("enemy_1213_mtrsnp"),
        sp("enemy_3008_lramiy"),
        json!({"spType":1,"increment":1,"initSp":0,"maxSp":5}),
        json!({"spType":2,"increment":2,"initSp":0,"maxSp":5}),
    ];
    let player = Input::default();
    let story = StoryState::cleared("main_00-01");
    let runes = [json!({
        "key":"enemy_skill_sp_max_init_add", "blackboard":[{"key":"init_sp","value":1}]
    })];
    let actual = cases.map(|sp| {
        let mut opening = BattleInput::replay(&player, &story);
        if sp["increment"] == 1 {
            opening.runes = &runes;
        }
        let attack = (sp["spType"] == 2).then(|| Fp::from(2));
        rows[0]["enemyData"]["spData"] = sp;
        let mut enemies = Rows::new(json!({slime: rows}));
        enemies.over(&data.enemies);
        data.enemies = enemies;
        let run = Run::load_with(&data, "main_00-01", &LEVEL_INPUTS, opening).unwrap();
        let mut b = BattleController::new(0);
        b.start_game(run.into());
        b.on_tick(|_, _| {});
        let route = b.stage().routes.level[2].clone();
        let id = b
            .spawn_enemy(MAIN, slime, route, false, Default::default())
            .unwrap();
        let unit = b.unit(id);
        let rate = unit.get(Attribute::SpRecovery);
        let initial = unit.sp.value();
        assert_eq!(unit.sp.increment(SpSource::Attack), attack);
        if initial == Fp::from(unit.sp.max) {
            assert!(b.change_own_sp(id, -initial, false));
            assert_eq!(b.unit(id).sp.value(), Fp::from(0));
        }
        let mut half_second = || {
            for _ in 0..15 {
                b.on_tick(|_, _| {});
            }
            b.unit(id).sp.value()
        };
        [rate, initial, half_second(), half_second()]
    });
    // Recovery panel, initial SP, then SP after 15 and 30 frames (after spending if full).
    let expected = [
        [0, 0, 0, 0],
        [0, 1, 0, 0],
        [2, 0, 1, 2],
        [1, 1, 1, 2],
        [1, 0, 0, 0],
    ];
    assert_eq!(actual, expected.map(|row| row.map(Fp::from)));
}

/// 442F718 and 4431540: a level that the database does not have is an error and not the next one, the rows add
/// up, and a skill is laid over the one with exactly its name.
#[test]
fn an_enemy_is_made_of_the_rows_up_to_its_level() {
    let data = GameData::open(Path::new("data")).unwrap();
    let log = Log::default();
    // The enemy of act53side_ex08 at its level there.
    let bomber = "enemy_1595_agbmes";
    assert!(data.enemy_layers(&log, bomber, 1).is_ok());
    assert!(data.enemy_layers(&Log::default(), bomber, 3).is_err());
    let hp = |level| {
        let own = data.enemy_layers(&log, bomber, level).unwrap();
        own.merge(bomber).unwrap().attributes[crate::engine::Attribute::MaxHp as usize]
    };
    assert_ne!(hp(0), hp(1));
    // 442F898 looks through all rows for the level, and 442F814 lays them up to the first one of a higher one.
    let mut mixed = GameData::open(Path::new("data")).unwrap();
    let mut rows = data.enemies.get(bomber).unwrap().clone();
    let mut second = rows[1].clone();
    second["level"] = json!(2);
    rows.as_array_mut().unwrap().insert(1, second);
    mixed.enemies = Rows::new(json!({ bomber: rows }));
    let levels = |level| {
        let own = mixed.enemy_layers(&log, bomber, level);
        own.map(|own| own.0.len())
    };
    assert_eq!(
        [0, 1, 2, -1].map(|level| levels(level).unwrap()),
        [1, 1, 4, 1]
    );
    assert!(levels(3).is_err());

    let id = "enemy_10134_pycspy";
    let named = |name: &str| {
        let mut own = data.enemies.get(id).unwrap()[0]["enemyData"].clone();
        let skill = &mut own["skills"][0];
        skill["prefabKey"] = json!(name);
        skill["blackboard"].as_array_mut().unwrap().truncate(1);
        let mut layers = data.enemy_layers(&log, id, 0).unwrap();
        let file = Path::new("test");
        layers.overwrite(Field::root(&log, file, &own)).unwrap();
        layers.merge(id).unwrap().parameters.skills
    };
    let boards = |name| {
        let skills = named(name);
        let rows = skills
            .iter()
            .filter(|own| own.prefab_key.eq_ignore_ascii_case("lasso"));
        let entries = |own: &super::EnemySkill| {
            let board = own.board.as_ref();
            board.map_or(0, |board| board.blackboard.entries().len())
        };
        rows.map(entries).collect::<Vec<_>>()
    };
    assert_eq!((boards("Lasso"), boards("LASSO")), (vec![3], vec![3, 1]));
    // 2B8B828: the prefab does not care for the case, and the last row is the one that counts.
    let prefabs = &PrefabData::open(Path::new("prefab_data")).unwrap();
    let graph = prefabs.graph(&log, id).unwrap();
    let rows = named("LASSO");
    let bound = super::spec::bind(&graph.enemy_skills, &rows);
    assert!(bound.iter().any(|(_, row)| row.prefab_key == "LASSO"));
    assert!(bound.iter().all(|(_, row)| row.prefab_key != "Lasso"));
    // 2B8B8D0: a row for a skill that the prefab does not have gives nothing.
    let rows = named("nobody");
    let bound = super::spec::bind(&graph.enemy_skills, &rows);
    assert!(bound.iter().all(|(_, row)| row.prefab_key != "nobody"));
}

/// 2A2D4BC: `camp_r_01` has three yokai of its own with one prefab, and an action names each by its own key.
#[test]
fn enemies_of_one_prefab_keep_their_own_keys() {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = &PrefabData::open(Path::new("prefab_data")).unwrap();
    let log = Log::default();
    let (file, level, _) = data.read_level(&log, "camp_r_01").unwrap();
    let refs = Field::root(&log, &file, &level["enemyDbRefs"]);
    let ids = ["a", "b", "c"].map(|own| format!("enemy_1105_tyokai_{own}"));
    let own = data.enemy_entries(prefabs, &refs, None).unwrap();
    let places = ids.each_ref().map(|id| own.position(id).unwrap());
    let keys = places.map(|i| &*own.0[i].prefab_key);
    // 2A2D4BC retains all thirteen preceding references, including those outside the main waves.
    assert_eq!((places, keys), ([13, 14, 15], ["enemy_1105_tyokai"; 3]));
}
