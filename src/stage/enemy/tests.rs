//! What the tables of enemies read of the shipped prefabs.
use crate::parts::controller::MOVE_CONTROLLERS;
use crate::parts::enemy::skill::{ENEMY_SKILL_BEHAVIOURS, ENEMY_SKILLS};
use crate::parts::unit::{UNITS, UnitKind};
use crate::read::Log;
use crate::stage::map::MotionMode;
use crate::stage::{GameData, PrefabData};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Classes whose shipped prefabs all have an EmptyAnimator or a MeshAnimator, which come with T11.
const OTHER_ANIMATORS: [&str; 5] = [
    "BObjectFollowerEnemy",
    "BounceEnemy",
    "EnemyLikeNeutral",
    "EnemyRistar",
    "FollowerEnemy",
];

/// The move controller that only TeamSideEnemy and ArkDexEnemy have, classes of P6.
const OF_OTHER_UNITS: [&str; 1] = ["SeparateMoveController"];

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
    of_units.insert("EntityLocateRange");
    let mut of_skills: BTreeSet<&str> = ENEMY_SKILLS.iter().map(|(name, _)| *name).collect();
    of_skills.extend(ENEMY_SKILL_BEHAVIOURS.iter().map(|(name, _)| *name));
    let of_talents = BTreeSet::from(["FootBallHudPluginTalent"]);
    let mut read: BTreeMap<&str, (Option<&str>, usize, usize)> = BTreeMap::new();
    for key in prefabs.enemy_keys() {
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
    let mut expected = [&OTHER_ANIMATORS[..], &OF_OTHER_UNITS].concat();
    expected.sort_unstable();
    let mut none = none;
    none.sort_unstable();
    assert_eq!(none, expected);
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
