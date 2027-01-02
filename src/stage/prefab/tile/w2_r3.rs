use super::*;
use crate::engine::{Blackboard, BlackboardValue::Number, By, Fp, edited_neighbours};
use crate::stage::{
    GridPosition as Grid,
    prefab::shipped::{LEVEL_INPUTS, Shipped},
};
use serde_json::json;

fn sample(key: &str, changes: &[(&str, Value)]) -> Judged<Definition> {
    Shipped::sample(&format!("tile/{key}"), changes, |_, _, h| {
        read(key, h, &LEVEL_INPUTS)
    })
}
fn board(level: &str, key: &str) -> Blackboard {
    let file = Path::new(level);
    Log::load(|log| {
        let level = log.json(file)?;
        let tile = level["mapData"]["tiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["tileKey"] == key)
            .unwrap();
        Blackboard::read(&Field::root(log, file, &tile["blackboard"]))
    })
    .unwrap()
}
#[test]
fn tile_start_runs_the_serialized_list_and_checks_each_node() {
    use crate::engine::BattleController;
    use crate::stage::{GameData, Input, Run};
    use crate::trace::Event;
    let load = |kind: &str| {
        let mut node = json!({
            "$type": "Torappu.Battle.Action.Nodes+LogExtraBattleInfoForTile",
            "_infoType": "DYNAMIC_BUFF_TILE_MODE", "_key": "initial"
        });
        let first = node.clone();
        node["_infoType"] = kind.into();
        let actions = json!([first, node]).to_string();
        sample(
            "tile_reed",
            &[("_actionsOnGameStart", json!([actions, []]))],
        )
    };
    let def = load("DYNAMIC_BUFF_TILE_MODE").unwrap();
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let mut run = Run::load(&data, "act22side_06", &LEVEL_INPUTS, &Input::default()).unwrap();
    run.stage.map.tile_mut(Grid { row: 3, col: 2 }).behaviours = def.behaviours;
    let mut b = BattleController::new(0);
    b.record_trace();
    b.start_game(run.into());
    let rows: Vec<_> = b
        .trace()
        .unwrap()
        .iter()
        .filter_map(|row| match &row.event {
            Event::Node {
                index,
                source,
                result,
                class,
                ..
            } if class.0 == "LogExtraBattleInfoForTile" => Some((*index, *source, *result)),
            _ => None,
        })
        .collect();
    assert_eq!(rows, [(0, 0, 1), (1, 0, 1)]);
    let why = load("UNKNOWN").err().unwrap();
    assert!(
        why.iter()
            .any(|(path, _)| path.contains("_actionsOnGameStart") && path.contains("_infoType")),
        "{why:?}"
    );
}

fn volcano() -> Definition {
    // The exported index does not yet include map_eruption_03 or common_firemagic_hit_01.
    sample(
        "tile_volcano",
        &[
            ("_castEffect", json!("sensi_skill_02_emoji_01")),
            ("_hitEffect", json!("")),
        ],
    )
    .unwrap()
}
#[test]
fn volcano_casts_once_on_the_slot_even_inside_the_extra_range() {
    let def = volcano();
    let g = Grid { row: 3, col: 5 };
    let mut bb = board("data/gamedata/levels/obt/main/level_main_04-07.json", "tile_volcano");
    bb.put("max_cnt", Number(1.));
    let (mut b, id, _) = edited_neighbours(|run| {
        let t = run.stage.map.tile_mut(g);
        t.class = def.class.clone();
        t.board = bb;
    });
    let hp = b.unit(id).hp;
    assert!(b.trigger_tile(g));
    assert_eq!(hp - b.unit(id).hp, Fp::from(1000));
    assert!(!b.trigger_tile(g));
    let why = sample("tile_volcano", &[("_extraTargetRange", json!([0, 0]))])
        .err()
        .unwrap();
    assert!(
        why.iter()
            .any(|(path, _)| path.contains("_extraTargetRange")),
        "{why:?}"
    );
    let why = sample(
        "tile_volcano",
        &[("_hitEffect", json!("missing")), ("_castEffect", json!(""))],
    )
    .err()
    .unwrap();
    assert!(
        why.iter().any(|(path, _)| path.contains("_hitEffect")),
        "{why:?}"
    );
}
#[test]
fn volcano_requires_combat_only_for_an_extra_enemy() {
    let def = volcano();
    let (mut b, op, _) = edited_neighbours(|_| {});
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let g = b.root_tile(op).unwrap();
    b.clear_blockees(op);
    b.release_from_blocker(enemy);
    let (x, y) = g.center();
    b.set_position(enemy, (x - 0.55, y));
    assert!(!b.enemies_on(g).contains(&enemy));
    let tile = b.tile_mut(g);
    tile.class = def.class.clone();
    tile.board.put("damage", Number(10.));
    def.class.init(&mut b, g);
    for combat in [false, true] {
        if combat {
            b.add_blockee(op, enemy);
        }
        assert_eq!(b.in_combat(enemy), combat);
        let hp = b.unit(enemy).hp;
        assert!(b.trigger_tile(g));
        assert_eq!(hp - b.unit(enemy).hp, Fp::from(if combat { 10 } else { 0 }));
    }
}
#[test]
fn uniform_draws_even_at_equal_bounds_and_stops_with_its_tile() {
    let def = volcano();
    let g = Grid { row: 3, col: 5 };
    let (mut b, id, _) = edited_neighbours(|_| {});
    let tile = b.tile_mut(g);
    tile.class = def.class.clone();
    tile.board = board("data/gamedata/levels/obt/main/level_main_04-07.json", "tile_volcano");
    for (key, value) in [("cd_min", 0.1), ("cd_max", 0.05), ("damage", 10.)] {
        tile.board.put(key, Number(value));
    }
    let trigger = &def.behaviours[0];
    def.class.init(&mut b, g);
    trigger.init(&mut b, g);
    let mut expected = b.clone();
    expected.random_imp().range_float(0.1, 0.1);
    trigger.start(&mut b, g);
    assert_eq!(
        b.clone().random_imp().range_float(0., 1.),
        expected.random_imp().range_float(0., 1.)
    );
    let mut stopped = b.clone();
    trigger.end(&mut stopped, g);
    for _ in 0..5 {
        b.on_tick(|_, _| {});
        stopped.on_tick(|_, _| {});
    }
    assert_eq!(stopped.unit(id).hp - b.unit(id).hp, Fp::from(10));
}
#[test]
fn volspread_requires_an_indexed_warning_and_waits_for_both_segments() {
    let load = |key| {
        sample(
            "tile_volspread",
            &[
                ("_preDelayEffect", json!(key)),
                ("_castEffect", json!("")),
                ("_hitEffect", json!("")),
            ],
        )
    };
    let why = load("not_indexed").err().unwrap();
    assert!(
        why.iter().any(|(path, _)| path.contains("_preDelayEffect")),
        "{why:?}"
    );
    let def = load("sensi_skill_02_emoji_01").unwrap();
    let (mut b, id, _) = edited_neighbours(|_| {});
    let g = b.root_tile(id).unwrap();
    let t = b.tile_mut(g);
    t.class = def.class.clone();
    for (key, value) in [("cd_min", 2.), ("cd_max", 2.), ("damage", 10.)] {
        t.board.put(key, Number(value));
    }
    let trigger = &def.behaviours[0];
    def.class.init(&mut b, g);
    trigger.init(&mut b, g);
    let mut stopped = b.clone();
    trigger.start(&mut b, g);
    for n in 1..=64 {
        b.on_tick(|_, _| {});
        stopped.on_tick(|_, _| {});
        if n == 50 || n == 64 {
            assert_eq!(
                stopped.unit(id).hp - b.unit(id).hp,
                Fp::from(if n == 50 { 0 } else { 10 })
            );
        }
    }
}

#[test]
fn gravity_signal_is_owned_by_the_pressed_button_and_requires_enough_block() {
    let key = "tile_grvtybtn";
    let effect = "sensi_skill_02_emoji_01";
    let mut pairs = Shipped::sample("tile/tile_grvtybtn", &[], |_, _, h| {
        let c = h.components.values().find(|c| c.name == BUTTON).unwrap();
        c.data.get("_effects").unwrap().field.value.clone()
    });
    for pair in pairs.as_array_mut().unwrap() {
        pair[1][0] = json!(effect);
    }
    let def = sample(key, &[("_effects", pairs)]).unwrap();
    let bb = board(
        "data/gamedata/levels/activities/act25side/level_act25side_07.json",
        key,
    );
    let data = crate::stage::GameData::open(Path::new("data/gamedata")).unwrap();
    let mut effects = crate::stage::effects::Effects::default();
    let terrain = Log::load(|log| {
        effects.terrain(
            &data,
            &LEVEL_INPUTS,
            crate::parts::node::User {
                log,
                file: Path::new("data/prefabs/tile/tile_grvtybtn.json"),
                path: key,
            },
            def.grants.as_ref().unwrap(),
            &bb,
        )
    })
    .unwrap();
    use crate::stage::{Input, Member, Operation, Run};
    let g = Grid { row: 2, col: 3 };
    let ctrl_tile = Grid { row: 2, col: 2 };
    let spot = Member {
        card: 1,
        character: "char_284_spot".into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let op = Member {
        card: 2,
        character: "char_201_moeshd".into(),
        skill: -1,
        skill_level: 0,
        ..spot.clone()
    };
    let deploy = |card, tile| Operation {
        stamp: (card as f32 / 30.).to_bits(),
        op: 0,
        card,
        tile,
        direction: 0,
    };
    let input = Input {
        squad: vec![spot, op],
        operations: vec![deploy(1, ctrl_tile), deploy(2, g)],
    };
    let mut run = Run::load(&data, "main_00-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    run.templates.extend(effects.templates);
    let tile = run.stage.map.tile_mut(g);
    tile.class = def.class.clone();
    tile.terrain = Some(terrain);
    tile.board = bb;
    let mut b = crate::engine::BattleController::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let ctrl = b.bottom(ctrl_tile).unwrap();
    let op = b.bottom(g).unwrap();
    assert!(b.has_skill(ctrl));
    b.leave_character_tiles(ctrl);
    b.character_mut(ctrl).tile = Grid { row: 0, col: 0 };
    b.common_locate_on_tile(ctrl, false, true);
    b.set_body_direction(ctrl, 0, false);
    let signal = |b: &crate::engine::BattleController| {
        b.skill(ctrl).board.int("button_signal").unwrap_or(-1)
    };
    b.unit_mut(op)
        .overwrite(crate::entity::Attribute::BlockCnt, Fp::from(1));
    assert!(b.trigger_tile(g));
    assert_eq!((signal(&b), b.unit(ctrl).direction), (2, 2));
    assert!(b.has_tile_effect(g, effect));
    assert_eq!(
        b.enabled_buffs(ctrl, "trap_gractrl_shake", By::Only(None))
            .count(),
        1
    );
    let mut other = b.clone();
    b.unit_mut(op)
        .overwrite(crate::entity::Attribute::BlockCnt, Fp::from(0));
    assert!(b.trigger_tile(g));
    assert_eq!(signal(&b), -1);
    assert!(b.has_tile_effect(g, effect));
    b.set_body_direction(ctrl, 0, false);
    def.class.idle_trigger(&mut b, g);
    assert!(!b.has_tile_effect(g, effect));
    assert_eq!(signal(&other), 2);
    assert!(other.has_tile_effect(g, effect));
    Arc::make_mut(&mut other.skill_mut(ctrl).board).put("button_signal", Number(0.));
    def.class.idle_trigger(&mut other, g);
    assert_eq!(signal(&other), 0);
}
