use super::{BuffTable, Field, Log, Path, Templates, User};
use crate::engine::{
    Attribute, BattleController, Blackboard,
    BlackboardValue::Number,
    BuffEvent, By, Fp, ObjectPtr,
    action::{ActionList, BUFF, FROM_PROJECTILE},
    context::AttackInfo,
    edited_neighbours,
};
use crate::entity::{BattleSide, DamageType, Element};
use crate::parts::NODES;
use crate::read::Table;
use crate::stage::{
    AssetKind, GameData, Parameters, Run, UnitRef,
    prefab::shipped::{LEVEL_INPUTS, Shipped, pick},
    schedule::{Action, Fragment, Wave},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());

const FILE: &str = "data/battle/buff_template_data.json";

fn template(key: &str) -> Value {
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| TABLE.get(log, key)).unwrap().unwrap()
}

fn actions(nodes: &Value, preprocess: bool) -> Result<ActionList, crate::read::LoadError> {
    Log::load(|log| {
        let root = Path::new("data");
        let file = Path::new(FILE);
        let buffs = BuffTable::new(root);
        let raw = BTreeMap::new();
        let rows = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
        t.component_actions(
            Field::root(log, file, nodes),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "actions",
            },
            super::Preprocess::shared(preprocess),
        )
    })
}

#[test]
fn character_cast_is_not_a_side_test() {
    let mut row = template("check_is_char_token_trap");
    let nodes = &mut row["eventToActions"]["ON_BUFF_START"];
    let list = actions(nodes, false).unwrap();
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
    let err = actions(nodes, false).unwrap_err().to_string();
    assert!(
        err.contains("_targetType: require an ActionTargetType"),
        "{err}"
    );
}

#[test]
fn sanity_attacks_load_their_break_before_battle() {
    let run = Run::load(&DATA, "act18d3_05", &LEVEL_INPUTS, &Default::default()).unwrap();
    assert_eq!(run.breaks.keys().collect::<Vec<_>>(), ["ep_break_sanity"]);
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[0].clone().unwrap();
    let id = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1151_dslntc",
            route,
            &Default::default(),
        )
        .unwrap();
    for _ in 0..2 {
        b.on_tick(|_, _| {});
    }
    let hp = b.unit(id).hp;
    let left = b.unit(id).ep.left(Element::Sanity);
    for (damage, broken) in [(left - Fp::from(1), false), (left, true)] {
        let mut b = b.clone();
        let mut hit = b.element_damage(damage, Element::Sanity, None, id);
        assert!(b.apply_modifier(id, &mut hit, false));
        assert_eq!(b.unit(id).ep.recovering, broken);
        let blast = Fp::from(6000) * Fp::from(100) * Fp::from_float(0.01);
        assert_eq!(hp - b.unit(id).hp, if broken { blast } else { Fp::from(0) });
        assert_eq!(
            b.stack_of(id, "palsy[stack]", By::Anyone, false),
            if broken { 3 } else { 0 }
        );
    }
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
    let mut raw = BTreeMap::new();
    for key in ["ep_break_fire", "ep_break_fire_char", "empty"] {
        raw.insert(key.into(), template(key));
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

fn install(run: &mut Run, key: &str, board: &Blackboard) {
    let root = Path::new("data");
    let buffs = BuffTable::new(root);
    let raw = [
        key,
        "empty",
        "ep_break_fire",
        "ep_break_fire_char",
        "ep_break_fire_enemy",
    ]
    .map(|name| (name.to_owned(), template(name)))
    .into();
    let mut t = Templates::new(
        NODES,
        &raw,
        (&buffs, &run.stage.breaks),
        (root, &LEVEL_INPUTS),
    );
    Log::load(|log| {
        t.read(
            &[(key, super::Subject { own: true })],
            board,
            User {
                log,
                file: Path::new(FILE),
                path: key,
            },
        )
    })
    .unwrap();
    assert_eq!(t.breaks.keys().collect::<Vec<_>>(), ["ep_break_fire"]);
    run.breaks.extend(t.breaks);
    run.templates.extend(t.read);
}

#[test]
fn duskls_calculates_fire_before_hp_and_keeps_the_ratio_only_in_this_battle() {
    let key = "enemy_1288_duskls";
    let unit = DATA
        .assemble(&LEVEL_INPUTS, UnitRef::Enemy { key, level: 0 })
        .unwrap();
    let Parameters::Enemy(enemy) = unit.parameters else {
        unreachable!()
    };
    let board = enemy.talent.blackboard.talent("aura");
    assert_eq!(board.number("ep_damage_ratio"), Some(1.));
    let loaded = Shipped::open()
        .ability_on(
            AssetKind::Enemy,
            key,
            "ToggleablePassiveBuffAbility",
            &board,
        )
        .unwrap();
    let grant = &loaded.specs.last().unwrap().meta.passive[0];
    let (mut b, _, target) = edited_neighbours(|run| install(run, &grant.key, &board));
    let source = b.enemies().next().unwrap().0;
    b.overwrite_raw(source, Attribute::Atk, Fp::from(150), true);
    let own = b
        .create_buff(
            (source, Some(source)),
            grant,
            grant.join(&board),
            None,
            None,
        )
        .unwrap();
    let bb = b.unit(source).buffs.board(own.uid).unwrap().clone();
    let calculate = |b: &mut BattleController| {
        let before = b.unit(target).ep.left(Element::Fire);
        let mut info = AttackInfo::new(Fp::from(1), DamageType::Pure, Fp::from(1));
        b.calculate_damage(Some(source), target, &mut info, true);
        before - b.unit(target).ep.left(Element::Fire)
    };
    let hp = b.unit(target).hp;
    let mut cold = b.clone();
    assert_eq!(calculate(&mut b), Fp::from(150));
    cold.remove_board_key(&bb, "ep_damage_ratio");
    assert_eq!(calculate(&mut cold), Fp::from(0));
    b.remove_board_key(&bb, "ep_damage_ratio");
    b.overwrite_raw(source, Attribute::Atk, Fp::from(85), true);
    assert_eq!(calculate(&mut b), Fp::from(85));
    b.remove_buff(own);
    assert_eq!(calculate(&mut b), Fp::from(0));
    assert_eq!(b.unit(target).hp, hp);
}

#[test]
fn burning_reed_debuff_precedes_the_blast_and_ends_with_the_break() {
    let file = Path::new("data/levels/activities/act22side/level_act22side_06.json");
    let board = Log::load(|log| {
        let row = log.json(file)?;
        Blackboard::read(&Field::root(log, file, &row["runes"][0]["blackboard"]))
    })
    .unwrap();
    let key = "buff_reed_flaming[ally]";
    let (mut b, _, id) = edited_neighbours(|run| install(run, key, &board));
    b.remove_buff_by_key(id, "moeshd_t_1[aura]");
    b.overwrite_raw(id, Attribute::MaxHp, Fp::from(4000), true);
    b.unit_mut(id).hp = b.unit(id).max_hp();
    b.overwrite_raw(id, Attribute::Res, Fp::from(40), true);
    let list = b.game().unwrap().run.templates[key].lists[&BuffEvent::BuffTrigger].clone();
    let h = b.boards.insert(board);
    let mut s = b.snapshot();
    s.source = None;
    s.target = Some(id);
    let trigger = |b: &mut BattleController| b.run_actions(&list, Some(&h), BUFF, &mut s.clone());
    b.unit_mut(id).ep.set(Element::Fire, Fp::from(40));
    let mut control = b.clone();
    control.write(Some(&h), "ep_damage", Number(0.));
    assert!(!trigger(&mut control));
    assert_eq!(control.unit(id).ep.left(Element::Fire), Fp::from(40));
    assert!(control.unit(id).hp < b.unit(id).hp);
    assert!(trigger(&mut b));
    assert_eq!(b.unit(id).get(Attribute::Res), Fp::from(20));
    assert_eq!(
        control.unit(id).hp - b.unit(id).hp,
        Fp::from(1200) * Fp::from(80) * Fp::from_float(0.01)
    );
    assert!(b.reduce_break(id, Fp::from(10)));
    assert_eq!(b.unit(id).get(Attribute::Res), Fp::from(40));
    assert!(!b.unit(id).ep.recovering);
}

#[test]
fn fixed_fire_scales_after_resistance_and_only_retains_the_scale() {
    let raw = template("blaze2_e_003_t[inverse]");
    let node = pick(&raw, "ApplyElementDamage").unwrap();
    let list = actions(&json!([node]), false).unwrap();
    assert_eq!(list.purpose(), 4);
    let (mut b, owner, id) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    s.buff = b
        .enabled_buffs(owner, "moeshd_t_1[self]", By::Anyone)
        .next();
    s.modifier.source = Some(ObjectPtr::new(&b, id));
    b.overwrite_raw(id, Attribute::EpResistance, Fp::from(1), true);
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "calculated_damage", Number(0.1));
    b.write(h, "ep_damage_ratio", Number(2.));
    b.write(h, "element_type", Number(Element::Water as i32 as f32));
    for _ in 0..2 {
        let before = b.unit(id).ep.left(Element::Fire);
        assert!(b.run_actions(&list, h, BUFF, &mut s));
        assert_eq!(
            (before - b.unit(id).ep.left(Element::Fire)).raw_value(),
            850403536
        );
        b.remove_board_key(&board, "ep_damage_ratio");
    }
    b.remove_board_key(&board, "calculated_damage");
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
}

#[test]
fn only_static_fire_without_projectile_cache_or_stacks_is_accepted() {
    let row = template("enemy_duskls_ep_damage");
    let nodes = &row["eventToActions"]["ON_CALCULATE_DAMAGE"];
    let error = actions(nodes, true).unwrap_err().to_string();
    assert!(
        error.contains("ApplyElementDamage without projectile preprocessing"),
        "{error}"
    );
    for (field, value) in [
        ("_elementDamageType", json!("SANITY")),
        ("_elementDamageType", json!("UNKNOWN")),
        ("_loadElementTypeFromBb", json!(true)),
        ("_multiplyWithBuffValidStackCnt", json!(true)),
        ("_forceUseProjectileCachedAtk", json!(true)),
        ("_targetType", json!("UNKNOWN")),
        ("_sourceType", json!("UNKNOWN")),
    ] {
        let mut changed = nodes.clone();
        changed[0][field] = value;
        let error = actions(&changed, false).unwrap_err().to_string();
        assert!(error.contains(FILE) && error.contains(field), "{error}");
    }
}
