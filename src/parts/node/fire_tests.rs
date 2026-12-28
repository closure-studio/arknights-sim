use super::{BuffTable, Field, Log, Path, Templates, User};
use crate::engine::{
    BattleController, Blackboard, By, Fp,
    action::{BUFF, FROM_PROJECTILE},
    edited_neighbours,
};
use crate::entity::{BattleSide, Element};
use crate::parts::NODES;
use crate::read::Table;
use crate::stage::{
    AssetKind, GameData, Run,
    prefab::shipped::{LEVEL_INPUTS, Shipped},
    schedule::{Action, Fragment, Wave},
};
use serde_json::json;
use std::{collections::BTreeMap, sync::LazyLock};

static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());

#[test]
fn character_cast_is_not_a_side_test() {
    let file = Path::new("data/battle/buff_template_data.json");
    let key = "check_is_char_token_trap";
    let mut row = Log::load(|log| Table::new(file.into()).get(log, key))
        .unwrap()
        .unwrap();
    let nodes = &mut row["eventToActions"]["ON_BUFF_START"];
    let read = |nodes: &serde_json::Value| {
        Log::load(|log| {
            let root = Path::new("data");
            let buffs = BuffTable::new(root);
            let raw = BTreeMap::new();
            let rows = BTreeMap::new();
            let mut t = Templates::new(NODES, &raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
            t.ability_actions(
                Field::root(log, file, nodes),
                &Blackboard::default(),
                User {
                    log,
                    file,
                    path: key,
                },
            )
        })
    };
    let list = read(nodes).unwrap();
    let (mut b, op, other) = edited_neighbours(|run| {
        // Both belong to Character even outside the profession mask of IsCharacter.
        run.squad[0].profession = 128;
        run.squad[1].profession = 256;
    });
    let enemy = b.enemies().next().unwrap().0;
    b.unit_mut(enemy).side = BattleSide::Ally;
    let mut s = b.snapshot();
    for (who, pass) in [
        (Some(op), true),
        (Some(other), true),
        (Some(enemy), false),
        (None, false),
    ] {
        s.target = who;
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), pass);
    }
    nodes[0]["_targetType"] = json!("UNSUPPORTED");
    let err = read(nodes).unwrap_err().to_string();
    assert!(
        err.contains("_targetType: require an ActionTargetType"),
        "{err}"
    );
}

#[test]
fn flame_attack_loads_only_fire_and_exhausts_it_after_the_main_hit() {
    let mut run = Run::load(&DATA, "main_09-11", &LEVEL_INPUTS, &Default::default()).unwrap();
    assert_eq!(run.breaks.keys().collect::<Vec<_>>(), ["ep_break_fire"]);
    run.stage.waves = vec![Wave {
        fragments: vec![Fragment {
            pre_delay: 0.,
            actions: vec![Action {
                key: Some("enemy_1173_duspfr".into()),
                ..Action::default()
            }],
        }],
        ..Wave::default()
    }];
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    while b.enemies().next().is_none() {
        assert!(b.fixed_frame_cnt() < 30);
        b.on_tick(|_, _| {});
    }
    let id = b.enemies().next().unwrap().0;
    while b.enemy(id).state() == Some(crate::engine::EnemyState::Born) {
        assert!(b.fixed_frame_cnt() < 90);
        b.on_tick(|_, _| {});
    }
    let skill = b.find_enemy_skill(id, "Flame", false).unwrap();
    let flame = b.enemy(id).skills[skill].ability.clone();
    let list = b.basic_actions(&flame).unwrap();
    let board = b.ability(&flame).board.clone();
    let amount = b.unit(id).atk() * b.fp(Some(&board), "ep_damage_ratio", 0.);
    assert_eq!(amount, Fp::from(500) * Fp::from_float(0.06));
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    let hit = |b: &mut BattleController| {
        b.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s.clone())
    };
    let mut control = b.clone();
    control
        .unit_mut(id)
        .ep
        .set(Element::Fire, amount + Fp::from(1));
    b.unit_mut(id).ep.set(Element::Fire, amount);
    assert!(hit(&mut control));
    assert_eq!(control.unit(id).ep.left(Element::Fire), Fp::from(1));
    assert!(hit(&mut b));
    assert!(b.game().unwrap().checked_result().unwrap().is_none());
    assert_eq!(b.unit(id).ep.element, Some(Element::Fire));
    assert!(b.unit(id).ep.recovering);
    assert_eq!(b.unit(id).ep.total, Fp::from(10));
    assert_eq!(
        control.unit(id).hp - b.unit(id).hp,
        Fp::from(7000) * Fp::from(100) * Fp::from_float(0.01)
    );
    assert_eq!(
        b.enabled_buffs(id, "ep_break_fire_enemy", By::Anyone)
            .count(),
        1
    );
    assert!(!hit(&mut b));
    assert_eq!(
        b.enabled_buffs(id, "ep_break_fire_enemy", By::Anyone)
            .count(),
        1
    );
}

#[test]
fn a_failed_break_reference_is_not_a_cache_hit_on_retry() {
    let run = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &Default::default()).unwrap();
    let root = Path::new("data");
    let buffs = BuffTable::new(root);
    let table = Table::new(root.join("battle/buff_template_data.json"));
    let mut raw = BTreeMap::new();
    for key in ["ep_break_fire", "ep_break_fire_char", "empty"] {
        raw.insert(
            key.into(),
            Log::load(|log| table.get(log, key)).unwrap().unwrap(),
        );
    }
    let mut t = Templates::new(
        NODES,
        &raw,
        (&buffs, &run.stage.breaks),
        (root, &LEVEL_INPUTS),
    );
    for _ in 0..2 {
        let err = Log::load(|log| {
            t.read_break(
                Element::Fire,
                User {
                    log,
                    file: root,
                    path: "Flame",
                },
            )
        })
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("ep_break_fire_enemy") && err.contains("require a template"),
            "{err}"
        );
        assert!(t.breaks.is_empty() && t.read.is_empty());
    }
}

#[test]
fn a_fire_attack_without_any_buff_requests_can_resolve_its_break() {
    let mut own = Shipped::open();
    let (key, class) = ("enemy_1007_slime", "MeleeAttack");
    own.set(
        AssetKind::Enemy,
        key,
        (class, "_elementDamageType"),
        json!(Element::Fire as i32),
    );
    own.ability(AssetKind::Enemy, key, class).unwrap();
    let mut board = Blackboard::default();
    board.put(
        "ep_damage_ratio",
        crate::engine::BlackboardValue::Number(0.5),
    );
    own.ability_on(AssetKind::Enemy, key, class, &board)
        .unwrap();
}
