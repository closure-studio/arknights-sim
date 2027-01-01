use super::{
    BattleController as B,
    ability_component_tests::{animated, install, owner, spec},
    ability_tests::load,
    side_tests::{DATA, start},
};
use crate::engine::{
    Arg, BattleEvent, Blackboard,
    BlackboardValue::{Number, String as Text},
    BuffId, Fp, GameMode, LegacyRandom, Listener, ObjectPtr,
    PlayerSide::{self, SideA, SideB},
    action::{ActionList, BUFF},
    context::Snapshot,
    scheduler::{self, MAIN},
};
use crate::parts::{
    NODES,
    ability::listener::{Attach, LISTENERS, Setting},
    buff::BuffTable,
    effect::Index,
    mode::{Firework, Rogue, Sandbox},
    node::{Templates, User},
    tile::TILES,
};
use crate::read::{Field, Log, Table};
use crate::stage::{
    BattleInput, GridPosition as Grid, Input, PrefabData, Run, StoryState, prefab::shipped,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, LazyLock},
};

mod action_effects;

const G: Grid = Grid { row: 2, col: 2 };
const H: Grid = Grid { row: 2, col: 3 };
const FX: &str = "enemy_nhapos_attack_range_end";
const TEMPLATE: &str = "data/battle/buff_template_data.json";
static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(TEMPLATE.into()));
fn node(key: &str, path: &str) -> Value {
    Log::load(|log| {
        Ok(TABLE.get(log, key)?.unwrap()["eventToActions"]
            .pointer(path)
            .unwrap()
            .clone())
    })
    .unwrap()
}
fn read(p: &PrefabData, v: Value) -> Result<ActionList, crate::stage::LoadError> {
    let root = Path::new("data");
    let file = Path::new(TEMPLATE);
    Log::load(|log| {
        let empty = BTreeMap::new();
        let buffs = BuffTable::new(root);
        let breaks = BTreeMap::new();
        let mut t = Templates::new(NODES, &empty, (&buffs, &breaks), (root, p));
        t.ability_actions(
            Field::root(log, file, &v),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "eventToActions",
            },
        )
    })
}
pub(super) fn action(key: &str, path: &str) -> ActionList {
    read(&DATA.1, json!([node(key, path)])).unwrap()
}
fn snapshot(b: &B, id: crate::engine::InstanceId) -> Snapshot {
    Snapshot {
        target: Some(id),
        source: Some(id),
        buff: Some(BuffId { target: id, uid: 0 }),
        tile: Some(G),
        ..b.snapshot()
    }
}
#[test]
fn prd_level_board_and_draws() {
    let (mut b, id) = owner();
    assert_eq!(b.game().unwrap().run.prd.len(), 101);
    let node = action(
        "act1autochess_bond_eff_indom[lowland]",
        "/ON_OWNER_FINISH/2",
    );
    let key = "prd#act1autochess_bond_eff_indom[lowland]";
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "real_prob", Number(0.3));
    let global = b.global_board(2);
    let mut random = LegacyRandom::new(0);
    random.next();
    *b.random_imp() = random.clone();
    let run = |b: &mut B| b.run_actions(&node, Some(&board), BUFF, &mut snapshot(b, id));
    for i in [1, 2] {
        assert!(!run(&mut b));
        assert_eq!(b.board(Some(&global)).int(key), Some(i));
        random.next();
    }
    let mut copy = b.clone();
    assert!(run(&mut b));
    assert_eq!(b.board(Some(&global)).int(key), Some(0));
    assert_eq!(copy.board(Some(&global)).int(key), Some(2));
    assert!(run(&mut copy));
    random.next();
    let next = random.next();
    assert_eq!(
        (b.random_imp().next(), copy.random_imp().next()),
        (next, next)
    );
    b.write(Some(&board), "real_prob", Number(-1.));
    assert!(!run(&mut b));
    assert_eq!(b.random_imp().next(), random.next());
    b.write(Some(&board), "real_prob", Number(1.7));
    assert!(run(&mut b));
    Arc::make_mut(&mut b.running_game().run).prd = Arc::default();
    assert!(!run(&mut b));
}
#[test]
fn packed_capacity_and_original_position() {
    let (mut b, id) = owner();
    let key = b.character_data(id).member.card;
    let original = (b.unit_key(id).to_owned(), b.shared(id).origin.unwrap());
    let mut sandbox = Sandbox::default();
    sandbox.packed.insert(key, vec![1, 0]);
    Arc::make_mut(&mut b.running_game().inputs).sandbox = Some(sandbox);
    let full = action(
        "sandbox_wrkwrk",
        "/ON_SANDBOX_OWNER_RES_CHANGED/0/_conditionNode",
    );
    let any = action("sandbox_resouce_trap[dying]", "/ON_BUFF_TRIGGER/0");
    let placed = action("sandbox_inherit_status", "/ON_BUFF_START/0/_conditionNode");
    let run = |b: &mut B, node: &ActionList| b.run_actions(node, None, BUFF, &mut snapshot(b, id));
    b.overwrite_raw(id, crate::entity::Attribute::BlockCnt, Fp::from(1), true);
    let level = b.global_board(2);
    assert!(run(&mut b, &any) && run(&mut b, &full) && run(&mut b, &placed));
    let mut copy = b.clone();
    b.write(Some(&level), "multiplier", Number(2.));
    let s = Arc::make_mut(&mut b.running_game().inputs)
        .sandbox
        .as_mut()
        .unwrap();
    s.original.push(original);
    assert!(run(&mut b, &any));
    assert!(!run(&mut b, &full));
    assert!(!run(&mut b, &placed));
    assert!(run(&mut copy, &full) && run(&mut copy, &placed));
    struct V3;
    impl GameMode for V3 {
        fn kind(&self) -> i32 {
            22
        }
    }
    copy.mode = Arc::new(V3);
    let uid = copy.instance_uid(id);
    Arc::make_mut(&mut copy.running_game().inputs)
        .sandbox
        .as_mut()
        .unwrap()
        .gathered
        .insert(uid, (1, 2));
    assert!(run(&mut copy, &any));
    assert!(!run(&mut copy, &full));
    assert!(!run(&mut copy, &placed));
}
#[test]
fn side_cost_is_absolute() {
    let mut r = load(
        "main_00-01",
        &[(super::ability_tests::SPOT, 160, (2, 2), 1)],
    );
    r.current = SideA;
    r.squad[0].side = SideB;
    r.operations.clear();
    r.cap = 9;
    r.initial = 4;
    let mut b = start(r);
    let check = action("lmlee_tr", "/ON_BUFF_TRIGGER/0/_failNodes/0/_conditionNode");
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "cost", Number(5.));
    let ask = |b: &mut B| b.run_actions(&check, Some(&board), BUFF, &mut b.snapshot());
    assert!(!ask(&mut b));
    b.update_cost(SideA, Fp::from_float(0.8));
    let mut copy = b.clone();
    assert_eq!(b.set_side_cost(PlayerSide::Default, 12), 9);
    assert!(ask(&mut b));
    assert_eq!(b.game().unwrap().player(SideB).cost, 4);
    b.set_side_cost(SideA, 4);
    b.update_cost(SideA, Fp::from_float(0.3));
    assert_eq!(b.game().unwrap().cost(), 4);
    copy.running_game().players.no_increase = true;
    assert_eq!(copy.set_side_cost(SideA, 6), 4);
}
struct Layers;
impl GameMode for Layers {
    fn multi_layer(&self) -> bool {
        true
    }
    fn sub_schedulers(&self, _: &mut B) -> Vec<scheduler::Input> {
        [(7, SideA), (8, SideB)]
            .map(|(index, layer)| scheduler::Input {
                index,
                layer,
                ..Default::default()
            })
            .to_vec()
    }
}
#[test]
fn source_scheduler_precedes_camera() {
    let (mut b, id) = owner();
    assert_eq!(b.current_sid(), MAIN);
    b.mode = Arc::new(Layers);
    b.running_game().driver = Default::default();
    b.init_schedulers();
    Arc::make_mut(&mut b.running_game().inputs).camera_layer = SideA;
    b.unit_mut(id).map_layer = SideB;
    let node = action("enemy_nhapos_t[born]", "/ON_BUFF_START/3");
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "add_weapon_effect", Number(0.5));
    b.scheduler_mut(7).total = 0;
    b.scheduler_mut(8).total = 4;
    b.scheduler_mut(8).counts.finished = 2;
    let p = ObjectPtr::new(&b, id);
    let ask = |b: &mut B| b.run_actions(&node, Some(&board), BUFF, &mut snapshot(b, id));
    assert_eq!(b.current_sid(), 7);
    assert!(!ask(&mut b));
    let mut copy = b.clone();
    b.remove_board_key(&board, "add_weapon_effect");
    b.within(
        |ctx| ctx.source = Some(p),
        |b| {
            assert_eq!(b.current_sid(), 8);
            assert!(ask(b));
        },
    );
    assert_eq!(b.current_sid(), 7);
    copy.write(Some(&board), "add_weapon_effect", Number(1.));
    copy.within(|ctx| ctx.source = Some(p), |b| assert!(!ask(b)));
}
#[test]
fn run_inputs_resolve_distinct_plate_cells() {
    let input = Input::default();
    let story = StoryState::cleared("main_00-01");
    let build = |animal: &str| {
        let mut opening = BattleInput::replay(&input, &story);
        let f = Firework {
            animal_id: animal.into(),
            slots: vec![
                ("firework_plate_1".into(), 0),
                ("firework_plate_2".into(), 0),
            ],
            ..Default::default()
        };
        opening.inputs.firework = Some(f);
        opening.inputs.rogue = Some(Rogue { hp: 3, max_hp: 4 });
        Run::load_with(&DATA.0, "main_00-01", &DATA.1, opening).unwrap()
    };
    let b = build("");
    assert!(b.inputs.firework.as_ref().unwrap().grids.is_empty());
    let r = build("firework_animal_2");
    let fire = r.inputs.firework.as_ref().unwrap();
    assert_eq!((fire.side, fire.level, fire.grids.len()), (3, 1, 3));
    let (mut b, id) = owner();
    struct RogueMode;
    impl GameMode for RogueMode {
        fn kind(&self) -> i32 {
            1
        }
    }
    b.mode = Arc::new(RogueMode);
    b.running_game().inputs = r.inputs;
    let name = "RoguelikeModeLifePointToggleChecker";
    let check = Log::load(|log| {
        let v = json!({"_minLifePoint":2,"_maxLifePoint":3,"_checkLifePointEqualMax":false});
        let mut o = Field::root(log, Path::new(name), &v).object()?;
        assert!(crate::parts::find(crate::parts::CHECKERS, name).is_some());
        let checker = crate::parts::checker::rogue(&mut o)?;
        o.close();
        Ok(checker)
    })
    .unwrap();
    let a = install(&mut b, id, spec(animated()));
    check.init(&mut b.ability_mut(&a).own);
    check.load(&mut b, &a);
    b.running_game().player_mut(PlayerSide::Default).life_point = 5;
    assert!(check.initial(&b, &a));
}

static INDEXED: LazyLock<PrefabData> = LazyLock::new(|| {
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let turn = json!({"$type":"EffectRandomRotate","_ignoreOwnerValid":true,"_rotateAlongXAxis":true,"_minRotateAngleAlongXAxis":0,"_maxRotateAngleAlongXAxis":1,"_rotateAlongYAxis":false,"_rotateAlongZAxis":false});
    let group = json!({"$type":"EmitterRandomGroup","_dontCheckOwner":true,"_useMainEffectPos":false,"_selfExcluded":true,"_effectPickFrom":["spin","enemy_vtsk_skill_01_range_01"]});
    let v = json!({"effects":{(FX):[group],"enemy_vtsk_skill_01_range_01":[turn.clone()],"spin":[turn.clone()],"turn":[turn],"fail":null,"common_empty":[]},"replace":{(super::ability_tests::SPOT):{"original":"turn"}},"whitelist":{(super::ability_tests::SPOT):[FX,"spin","enemy_vtsk_skill_01_range_01"]}});
    p.effects = Some(Arc::new(
        Log::load(|log| Index::read(Field::root(log, Path::new("effect_index.json"), &v))).unwrap(),
    ));
    p
});
#[test]
fn a_buff_effect_is_created_once_until_its_last_release() {
    let (mut b, id) = owner();
    let give = |b: &mut B, key: &str, instant: bool| {
        let mut given = super::buff_service_tests::alone("shown");
        given.edit().template = None;
        if instant {
            given = given.lasts(0.);
        }
        b.create_buff_with_effect(
            (id, None),
            &given.data,
            Blackboard::default(),
            None,
            None,
            Some((key.into(), INDEXED.effects.clone().unwrap())),
        )
    };
    let mut rng = b.random_trivial().clone();
    assert!(give(&mut b, "spin", true).is_none());
    let a = give(&mut b, "spin", false).unwrap();
    let c = give(&mut b, "spin", false).unwrap();
    rng.next();
    assert_eq!(b.random_trivial().next(), rng.next());
    let fork = b.clone();
    for (buff, count) in [(a, 1), (c, 0)] {
        b.end_buff(id, buff.uid);
        b.finish_buffs(id);
        assert_eq!(b.unit(id).buffs.effects.len(), count);
    }
    assert_eq!(fork.unit(id).buffs.effects["spin"].1, 2);
    give(&mut b, "spin", false).unwrap();
    rng.next();
    assert_eq!(b.random_trivial().next(), rng.next());
}

#[test]
fn a_replacement_must_not_reenter_its_emitter() {
    let v = json!({"effects":{"a":[{"$type":"EmitterRandomGroup","_dontCheckOwner":true,"_useMainEffectPos":false,"_selfExcluded":true,"_effectPickFrom":["b"]}],"b":[]},"replace":{"unit":{"b":"a"}}});
    let err = Log::load(|log| Index::read(Field::root(log, Path::new("effect_index.json"), &v)))
        .unwrap_err();
    assert!(err.to_string().contains("acyclic"));
}
#[test]
fn factory_result_gates_successor_and_nested_draws() {
    let mut request = node("enemy_nhapos_t[born]", "/ON_OWNER_KILLED/0");
    let mut unlisted = request.clone();
    unlisted["_effectKey"] = json!("absent");
    let err = read(&DATA.1, json!([unlisted])).unwrap_err();
    assert!(err.to_string().contains("effect_index.json"));
    let (mut b, id) = owner();
    let mut s = snapshot(&b, id);
    s.source = None;
    let board = b.boards.insert(Blackboard::default());
    let list = |v: Value| {
        read(
            &INDEXED,
            json!([v,{"$type":"ModifyCost","_sourceType":"SOURCE","_blackboardKey":"delta"}]),
        )
        .unwrap()
    };
    b.write(Some(&board), "delta", Number(-1.));
    let mut rng = b.random_trivial().clone();
    let cost = b.game().unwrap().cost();
    assert!(b.run_actions(&list(request.clone()), Some(&board), BUFF, &mut s));
    assert_eq!(b.game().unwrap().cost(), cost - 1);
    rng.next();
    rng.next();
    assert_eq!(b.random_trivial().next(), rng.next());
    let index = INDEXED.effects.as_ref().unwrap();
    assert_eq!(
        index
            .create(&mut b, "original", Some(id), Some(id), false)
            .as_deref(),
        Some("common_empty")
    );
    assert_eq!(
        index
            .create(&mut b, "original", Some(id), None, false)
            .as_deref(),
        Some("turn")
    );
    rng.next();
    request["_effectKey"] = json!("fail");
    s.target = None;
    request["_targetType"] = json!("TARGET");
    assert!(!b.run_actions(&list(request.clone()), Some(&board), BUFF, &mut s));
    request["_targetType"] = json!("BUFF_OWNER");
    request["_createEffectHoldBySource"] = json!(true);
    request["_sourceType"] = json!("SOURCE");
    request["_useSourceFaceVactor"] = json!(false);
    request["_useSourceToTargetDirection"] = json!(false);
    request["_effectKey"] = json!("turn");
    b.write(Some(&board), "delta", Number(1.));
    assert!(b.run_actions(&list(request), Some(&board), BUFF, &mut s));
    assert_eq!(b.game().unwrap().cost(), cost);
    assert_eq!(b.random_trivial().next(), rng.next());
}
#[test]
#[should_panic(expected = "effect_index.json: unindexed effect absent")]
fn a_runtime_effect_key_requires_an_index_entry() {
    let (mut b, _) = owner();
    INDEXED
        .effects
        .as_ref()
        .unwrap()
        .create(&mut b, "absent", None, None, false);
}
#[test]
fn delay_is_between_earlier_effects_and_the_projectiles_main_effect() {
    use super::{
        buff_tests::run_for,
        projectile_rule_tests::field,
        projectile_tests::{fire, made, simple},
    };
    let mut shot = made("test", simple(5.), vec![]);
    shot.base.delay = 0.1;
    shot.base.main = Some("turn".into());
    let shot = Arc::new(shot);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let index = INDEXED.effects.as_ref().unwrap().clone();
    Arc::make_mut(&mut b.running_game().run).effects = Some(index.clone());
    let mut rng = b.random_trivial().clone();
    index.create(&mut b, FX, None, None, false).unwrap();
    let id = fire(&mut b, &a, &shot, one);
    assert!(!b.borned(id));
    let mut copy = b.clone();
    for _ in 0..3 {
        rng.next();
    }
    assert_eq!(copy.random_trivial().next(), rng.next());
    run_for(&mut b, 6);
    assert!(b.borned(id));
    assert_eq!(b.random_trivial().next(), rng.next());
}
#[test]
fn held_key_finishes_independently() {
    let mut request = node("enemy_vtsk_skillRange", "/ON_BUFF_FINISH/0");
    let (mut b, id) = owner();
    let mut s = snapshot(&b, id);
    let key = "enemy_vtsk_skill_01_range_01";
    request["_holdIt"] = json!(true);
    request["_verifyBeforeCreate"] = json!(true);
    let list = read(&INDEXED, json!([request.clone()])).unwrap();
    let mut rng = b.random_trivial().clone();
    for _ in 0..2 {
        assert!(b.run_actions(&list, None, BUFF, &mut s));
    }
    rng.next();
    assert_eq!(b.random_trivial().next(), rng.next());
    let copy = b.clone();
    let finish=read(&INDEXED,json!([{"$type":"FinishSpecifiedTileHoldingEffect","_tileKeyRow":"","_tileKeyCol":"","_targetType":"TARGET","_effectKey":key}])).unwrap();
    assert!(b.run_actions(&finish, None, BUFF, &mut s));
    assert!(!b.has_tile_effect(G, key) && copy.has_tile_effect(G, key));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    rng.next();
    assert_eq!(b.random_trivial().next(), rng.next());
    request["_effectKey"] = json!("fail");
    assert!(!b.run_actions(
        &read(&INDEXED, json!([request])).unwrap(),
        None,
        BUFF,
        &mut s
    ));
    assert!(!b.has_tile_effect(G, "fail"));
}
fn conveyor(b: &mut B, id: crate::engine::InstanceId) -> crate::entity::AbilityRef {
    let part = Log::load(|log| {
        let v = json!({"_useCasterFacing":true,"_invert":true,"_direction":3,"_speed":1.0});
        let mut row =
            Field::root(log, Path::new("character/char_4235_thumpy.json"), &v).object()?;
        let belt =
            crate::parts::find(LISTENERS, "ConveyorEnemyTileListener").unwrap()(&mut row, None)?;
        row.close();
        Ok(belt)
    })
    .unwrap();
    Arc::make_mut(&mut b.running_game().run).effects = INDEXED.effects.clone();
    let a = install(
        b,
        id,
        spec(Attach {
            base: animated(),
            listeners: vec![part],
            duration: 0.,
            duration_key: String::new(),
            fixed_target: true,
            fixed_direct: true,
            clear: true,
            guard: true,
            settings: vec![Setting {
                count: 1,
                key: "original".into(),
                start: String::new(),
                end: String::new(),
            }],
        }),
    );
    let selector = super::search_tests::tiles(json!({}), json!({})).give(b, id);
    b.ability_mut(&a).selector = Some(selector);
    a
}
#[test]
fn conveyor_listener_removes_one_and_always_notifies() {
    let (mut b, id) = owner();
    let a = conveyor(&mut b, id);
    let mut rng = b.random_trivial().clone();
    assert!(b.cast_on(&a, Some(id), None, false));
    let h = b.tile_listeners(G)[0].clone();
    b.tile_handler(G, &h, true);
    let v = b
        .tile_board(G)
        .unwrap()
        .number("conveyor_velocity_x")
        .unwrap();
    assert_eq!(v, 1.);
    let count = b.global_board(2);
    let board = count.clone();
    let cb: Listener = Arc::new(move |b, (_, arg)| {
        if arg != Arg::Grid(G) {
            return;
        }
        let n = b.board(Some(&board)).int("removed").unwrap_or(0);
        b.write(Some(&board), "removed", Number((n + 1) as f32));
    });
    b.events
        .listen(BattleEvent::TileListenerRemoved, false, &cb);
    let mut copy = b.clone();
    for n in [1, 0, 0] {
        b.tile_handler(G, &h, false);
        assert_eq!(b.tile_listeners(G).len(), n);
        assert_eq!(
            b.tile_board(G).unwrap().number("conveyor_velocity_x"),
            Some(n as f32)
        );
    }
    assert_eq!(b.board(Some(&count)).int("removed"), Some(3));
    assert_eq!(copy.tile_listeners(G).len(), 2);
    let second = conveyor(&mut copy, id);
    assert!(copy.cast_on(&second, Some(id), None, false));
    assert_eq!(copy.random_trivial().next(), rng.next());
    copy.tick_tiles(Fp::from(0));
    for _ in copy.all_tiles() {
        rng.next();
    }
    assert_eq!(copy.random_trivial().next(), rng.next());
    copy.detach_ability(&second);
    assert_eq!(
        copy.tile_board(G).unwrap().number("conveyor_velocity_x"),
        Some(v)
    );
}
#[test]
fn shared_effects_wait_for_the_map_and_restart_only_for_one_holder() {
    let (mut b, id) = owner();
    let first = conveyor(&mut b, id);
    let second = conveyor(&mut b, id);
    let mut rng = b.random_trivial().clone();
    let mut check = |b: &mut B, draw: bool| {
        assert_eq!(b.random_trivial().next(), rng.next());
        b.tick_tiles(Fp::from(0));
        if draw {
            rng.next();
        }
        assert_eq!(b.random_trivial().next(), rng.next());
    };
    b.share_tile_effect(G, "turn", &first, false);
    b.release_tile_effect(G, "turn", &first);
    check(&mut b, false);
    b.share_tile_effect(G, "turn", &first, false);
    b.share_tile_effect(G, "turn", &second, false);
    check(&mut b, true);
    b.share_tile_effect(G, "turn", &first, true);
    check(&mut b, false);
    b.release_tile_effect(G, "turn", &second);
    b.share_tile_effect(G, "turn", &first, true);
    check(&mut b, true);
    b.refresh_options_only(G, 16, None);
    b.refresh_options_only(G, 1, None);
    check(&mut b, true);
}
#[test]
fn tile_board_survives_restore_and_forks() {
    let (mut b, id) = owner();
    let a = conveyor(&mut b, id);
    assert!(b.cast_on(&a, Some(id), None, false));
    let k = "conveyor_velocity_x";
    let uid = b.tile_uid(G);
    assert_eq!(uid, 1 + G.row as u32 * b.map().width as u32 + G.col as u32);
    b.tile_mut(G).board.put(k, Number(2.));
    assert_eq!(b.tile_board(G).unwrap().int(k), Some(2));
    b.tile_mut(G).board.put(k, Text("east".into()));
    b.restore_tile(G);
    let copy = b.clone();
    b.tile_mut(G).board.remove(k);
    assert!(!b.tile_board(G).unwrap().has(k));
    assert_eq!(copy.tile_uid(G), uid);
    assert_eq!(copy.tile_board(G).unwrap().text(k), Some("east"));
}
#[test]
fn duplicate_checker_veto_has_no_listener() {
    let (mut b, id) = owner();
    let a = install(&mut b, id, spec(shipped::prohibit(&DATA.1)));
    b.tick_ability(&a, Fp::from(0));
    let g = b
        .all_tiles()
        .find(|&g| !b.checkers(g).is_empty() && b.bottom(g).is_none())
        .unwrap();
    let h = b.checkers(g)[0].clone();
    b.build_checker(g, &h, true);
    let copy = b.clone();
    for allowed in [false, true] {
        b.build_checker(g, &h, false);
        assert_eq!(b.extra_buildable(g, None), allowed);
    }
    assert!(!copy.extra_buildable(g, None));
    assert!(b.tile_listeners(g).is_empty());
}
#[test]
fn height_belongs_to_one_cell() {
    let mut r = load("main_00-01", &[]);
    let tile = DATA
        .1
        .tile(&Log::default(), "tile_stairs")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    assert_eq!(tile.behaviours.len(), 1);
    for g in [G, H] {
        r.stage.map.tile_mut(g).behaviours = tile.behaviours.clone();
    }
    r.stage.map.tile_mut(G).highland = false;
    r.stage.map.tile_mut(H).highland = true;
    let high = r.highland;
    assert!(r.squad.is_empty() && high > 0.);
    let mut b = start(r);
    assert_eq!(b.tile(G).height, 0.2);
    assert_eq!(b.tile_point(G)[2], -0.2);
    assert_eq!(b.tile_point(H)[2], -(high + 0.2));
    let copy = b.clone();
    b.tile_mut(G).height += 0.3;
    b.tile_mut(G).overlap_height = Some(0.4);
    b.tile_mut(H).highland = false;
    assert_eq!(b.tile_point(G), copy.tile_point(G));
    assert_eq!(b.tile_point(H), copy.tile_point(H));
    b.restore_tile(G);
    assert_eq!(
        (b.tile(G).height, b.tile(H).height, copy.tile(G).height),
        (0.5, high + 0.2, 0.2)
    );
}
#[test]
fn season_updates_origin_and_rewrite_keeps_pass() {
    let mut r = load("main_00-01", &[]);
    Arc::make_mut(&mut r.inputs).sandbox = Some(Sandbox {
        season: 1,
        ..Default::default()
    });
    let tile = r.stage.map.tile_mut(G);
    tile.conditions = 2;
    tile.buildable = 2;
    tile.behaviours = Arc::from([shipped::season(&DATA.1)]);
    let mut b = start(r);
    assert_eq!((b.tile(G).conditions, b.tile(G).buildable), (1, 1));
    b.advanced_mask(G, 4, true, false);
    assert_eq!(b.tile(G).conditions, 5);
    let copy = b.clone();
    b.advanced_mask(G, 4, false, false);
    assert_eq!((b.tile(G).conditions, copy.tile(G).conditions), (1, 5));
    let pass = b.tile(G).passable;
    let mut s = b.snapshot();
    s.tile = Some(G);
    let edit = action("ltrock_hit[tile]", "/ON_BUFF_START/7");
    assert!(b.run_actions(&edit, None, BUFF, &mut s));
    assert_eq!((b.tile(G).conditions, b.tile(G).passable), (32, pass));
    b.restore_tile(G);
    assert_eq!((b.tile(G).buildable, b.tile(G).conditions), (1, 2));
}
#[test]
fn blocked_rewrite_rolls_back_but_batch_defers_routes() {
    let mut b = start(super::deck_tests::linked(
        crate::entity::card::Policy::Default,
    ));
    let mut s = b.snapshot();
    s.tile = Some(G);
    let original = b.tile(G).buildable;
    b.tile_mut(G).buildable = 3;
    let mut v = node("ltrock_hit[tile]", "/ON_BUFF_START/7");
    v["_keepCurrentPassableMask"] = json!(false);
    v["_isObstacleLike"] = json!(false);
    let list = read(&DATA.1, json!([v])).unwrap();
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.tile(G).buildable, original);
    b.running_game().stage.routes.begin_batch();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let mut copy = b.clone();
    s.tile = Some(H);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let stage = &mut b.running_game().stage;
    stage.routes.end_batch(&stage.map, true);
    assert!(!stage.routes.all_reachable(&stage.map, true, false));
    copy.restore_tile(G);
    let stage = &mut copy.running_game().stage;
    stage.routes.end_batch(&stage.map, true);
    assert!(stage.routes.all_reachable(&stage.map, true, false));
}
#[test]
fn healing_tile_grants_only_on_allied_entry_before_birth() {
    use super::{
        ability_tests::SPOT,
        side_tests::{advance_until, buffs, events},
    };
    use crate::trace::Event;
    let mut b = start(load("main_02-10", &[(SPOT, 420, (2, 6), 1)]));
    advance_until(&mut b, |b| b.fixed_frame_cnt() >= 421);
    let at = Grid { row: 6, col: 7 };
    assert_eq!(&*b.tile(at).key, "tile_healing");
    let enemy = b.enemies_on(at)[0];
    let id = b.bottom(Grid { row: 2, col: 6 }).unwrap();
    let buffs = buffs(&b);
    let grants: Vec<_> = events(&b)
        .filter_map(|row| match row {
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } if buffs[buff].1 == "tile_healing" => Some((*uid, buffs[buff].0)),
            _ => None,
        })
        .collect();
    let uid = b.instance_uid(id);
    assert_eq!(grants, [(uid, uid)], "enemy {}", b.instance_uid(enemy));
    {
        let mut birth = events(&b)
            .skip_while(|row| !matches!(row, Event::Deploy { uid: own, .. } if *own == uid));
        assert!(matches!(birth.nth(1), Some(Event::Init { .. })));
        assert!(matches!(birth.next(), Some(Event::BuffNew { key, .. }) if key == "tile_healing"));
        assert!(matches!(
            birth.next(),
            Some(Event::BuffOn { buff: 1.., .. })
        ));
        assert!(matches!(birth.next(), Some(Event::Panel { .. })));
    }
    struct NoCrossing;
    impl crate::parts::tile::TileHandler for NoCrossing {
        fn crossing(&self, _: &mut B, _: Grid, _: crate::engine::InstanceId, _: bool) {
            panic!("a rally does not move the unit");
        }
    }
    let mut switched = b.clone();
    let listener: crate::parts::tile::Handler = Arc::new(NoCrossing);
    switched.tile_handler(switched.grid(id), &listener, true);
    let healing = |b: &B| {
        b.enabled_buffs(id, "tile_healing", crate::engine::By::Anyone)
            .next()
            .unwrap()
    };
    let old = healing(&switched);
    assert!(switched.remove_buff(old));
    assert!(super::node_tests::run(
        &mut switched,
        id,
        0,
        &[super::node_tests::rally()]
    ));
    assert_ne!(healing(&switched), old);
    b.leave_character_tiles(id);
    assert_eq!(
        b.enabled_buffs(id, "tile_healing", crate::engine::By::Anyone)
            .count(),
        0
    );
}

#[test]
fn enemy_tile_entry_and_born_listeners_straddle_the_panel_and_foot() {
    use super::{
        buff_tests::buff,
        options_tests::asks,
        side_tests::{advance_until, buffs, events},
    };
    use crate::{entity::BattleSide, stage::effects::Terrain, trace::Event};
    let mut run = load("main_01-01", &[]);
    let at = Grid { row: 3, col: 0 };
    run.stage.map.tile_mut(at).terrain = Some(Arc::new(Terrain {
        side: Some(BattleSide::Ally),
        options: asks(2, (true, true)),
        clear: true,
        mode: 0,
        groups: vec![vec![super::ability_component_tests::grant("road", 5)]],
        enemy_switch: false,
    }));
    for later in [true, false] {
        let mut b = B::new(0);
        b.set_remote(super::Remote {
            delay_tile_update: later,
            ..Default::default()
        });
        b.record_trace();
        b.start_game(Arc::new(run.clone()));
        let born: Listener = Arc::new(|b, (who, _)| {
            b.add_buff(who.unwrap(), None, buff("born", &[])).unwrap();
        });
        b.events.listen(BattleEvent::UnitBorn, false, &born);
        advance_until(&mut b, |b| !b.enemies_on(at).is_empty());
        let uid = b.instance_uid(b.enemies_on(at)[0]);
        let buffs = buffs(&b);
        let order: Vec<_> = events(&b)
            .filter_map(|e| match e {
                Event::Init { uid: own, .. } if *own == uid => Some("init"),
                Event::Panel { uid: own, .. } if *own == uid => Some("panel"),
                Event::Foot { uid: own, .. } if *own == uid => Some("foot"),
                Event::BuffOn {
                    uid: own,
                    buff: buff @ 1..,
                } if *own == uid => Some(buffs[buff].1),
                _ => None,
            })
            .collect();
        let mut expected = vec!["init", "panel", "born", "foot"];
        if later {
            expected.push("road");
        }
        assert_eq!(order, expected);
    }
}

#[test]
fn tile_none_keeps_literal_sides_and_skips_source_checks() {
    use crate::engine::{Flag, TargetOptions};
    let def = DATA
        .1
        .tile(&Log::default(), "tile_poison")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    let grants = def.grants.as_ref().unwrap();
    let (mut b, id) = owner();
    b.add_buff(
        id,
        None,
        super::buff_tests::flagged("free", Flag::AllyTargetFree),
    )
    .unwrap();
    let options =
        TargetOptions::bind_from(grants.options.clone(), &b, grants.side, ObjectPtr::NULL);
    assert!(options.verify(&b, id));
    b.unit_mut(id).side = crate::entity::BattleSide::Enemy;
    assert!(!options.verify(&b, id));
}

#[test]
fn a_trigger_counts_first_then_runs_behaviours_before_the_tile() {
    #[derive(Debug)]
    struct Part(u8);
    impl crate::parts::tile::TileClass for Part {
        fn init(&self, b: &mut B, g: Grid) {
            let board = &mut b.tile_mut(g).board;
            assert_eq!(board.int("dynamic").unwrap_or(0), i32::from(self.0 - 1));
            if self.0 < 3 {
                board.put("dynamic", Number(self.0.into()));
            }
        }
        fn triggerable(&self, _: &B, _: Grid, n: i32) -> bool {
            n == 0
        }
        fn trigger(&self, b: &mut B, g: Grid, n: i32) {
            assert_eq!(n, 1);
            assert!(!b.trigger_tile(g));
            b.cell_state(g).get_mut::<Vec<u8>>().push(self.0);
        }
    }
    let mut r = load("main_00-01", &[]);
    let tile = r.stage.map.tile_mut(G);
    let stage = crate::stage::Stage::load(&DATA.0, "act16d5_02", &DATA.1).unwrap();
    tile.terrain = stage.map.tile(Grid { row: 4, col: 3 }).terrain.clone();
    tile.class = Arc::new(Part(3));
    tile.behaviours = vec![
        Arc::new(Part(1)) as Arc<dyn crate::parts::tile::TileClass>,
        Arc::new(Part(2)),
    ]
    .into();
    let mut b = start(r);
    assert_eq!(b.tile_mode(G), Some(2));
    b.cell_state(G).add(Vec::<u8>::new());
    assert!(b.trigger_tile(G));
    assert_eq!(b.cell(G).get::<Vec<u8>>(), &[1, 2, 3]);
}

#[test]
fn a_departing_slot_clears_the_tiles_list_but_not_another_characters_buff() {
    let (mut b, id, other) = super::talent_tests::neighbours();
    let g = b.character(id).tile;
    b.tile_mut(g).terrain = Some(Arc::new(crate::stage::effects::Terrain {
        side: None,
        options: super::options_tests::asks(3, (true, true)),
        clear: true,
        enemy_switch: false,
        mode: 0,
        groups: vec![
            vec![super::ability_component_tests::grant("tile_mode", 5)],
            vec![],
        ],
    }));
    b.grant_tile(g, id, true, false);
    assert_eq!(
        b.enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
            .count(),
        1
    );
    b.grant_tile(g, other, false, false);
    assert_eq!(
        b.enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
            .count(),
        1
    );
}

#[test]
fn trigger_limit_and_mode_refresh() {
    let mut r = load("main_00-01", &[]);
    let toggle=Log::load(|log|{
        let v=json!({"_toggleOptions":{"buildableType":2,"passableMask":3,"advancedBuildMask":1,"overrideObstacleLikeMoveCost":false,"heightType":0,"forceSetHeightType":false}});
        let mut o=Field::root(log,Path::new("tile/ToggleTile.json"),&v).object()?;
        let class=crate::parts::find(TILES,"Torappu.Battle.ToggleTile").unwrap()(&mut o)?;
        o.close();Ok(class)
    }).unwrap();
    for g in [G, H] {
        r.stage.map.tile_mut(g).class = toggle.clone();
    }
    let mut b = start(r);
    b.tile_mut(G).conditions = 16;
    assert!(!b.trigger_tile(G));
    b.tile_mut(G).conditions = 1;
    assert!(b.trigger_tile(G));
    assert_eq!(b.tile(G).buildable, 2);
    let mut copy = b.clone();
    assert!(!b.trigger_tile(G) && !copy.trigger_tile(G));
    assert!(copy.trigger_tile(H));
    let def = DATA
        .1
        .tile(&Log::default(), "tile_toxic")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    let grants = def.grants.as_ref().unwrap();
    let (mut b, id) = owner();
    let mut terrain = crate::stage::effects::Terrain {
        side: grants.side,
        options: grants.options.clone(),
        clear: grants.clear,
        enemy_switch: grants.enemy_switch,
        mode: 0,
        groups: vec![
            vec![],
            vec![],
            vec![super::ability_component_tests::grant("tile_mode", 5)],
        ],
    };
    terrain.options = super::options_tests::asks(3, (true, true));
    b.tile_mut(G).terrain = Some(Arc::new(terrain));
    b.tile_mut(G).class = def.class.clone();
    let mut before = b.clone();
    struct Order(i32);
    impl crate::parts::tile::TileHandler for Order {
        fn changed(
            &self,
            b: &mut B,
            g: crate::stage::GridPosition,
            _: crate::engine::InstanceId,
            _: bool,
        ) {
            let n = b.tile(g).board.int("order").unwrap_or(0);
            b.tile_mut(g)
                .board
                .put("order", Number((n * 10 + self.0) as f32));
        }
        fn crossing(
            &self,
            b: &mut B,
            g: crate::stage::GridPosition,
            id: crate::engine::InstanceId,
            entered: bool,
        ) {
            if entered {
                assert!(
                    b.enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
                        .next()
                        .is_none()
                );
            }
            self.changed(b, g, id, entered);
        }
    }
    for n in 1..=2 {
        let h: crate::parts::tile::Handler = Arc::new(Order(n));
        before.tile_handler(G, &h, true);
    }
    before.tile_changed(G, id, true);
    assert_eq!(before.tile(G).board.int("order"), Some(12));
    before.switch_tile(G, 1);
    before.terrain_crossing(G, id, false);
    before.terrain_crossing(G, id, true);
    assert_eq!(before.tile(G).board.int("order"), Some(122121));
    assert!(
        before
            .enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
            .next()
            .is_some()
    );
    assert!(b.switch_tile(G, 1));
    assert!(
        b.enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
            .next()
            .is_some()
    );
    let copy = b.clone();
    let mut past = copy.clone();
    assert!(past.switch_tile(G, 2));
    assert_eq!(past.tile_mode(G), Some(2));
    assert!(!past.switch_tile(G, 2));
    assert!(
        past.enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
            .next()
            .is_none()
    );
    let mut s = snapshot(&b, id);
    let node = action("ltrock_hit[tile]", "/ON_BUFF_START/5");
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&node, Some(&board), BUFF, &mut s));
    assert_eq!((b.tile_mode(G), copy.tile_mode(G)), (Some(0), Some(1)));
    assert!(
        b.enabled_buffs(id, "tile_mode", crate::engine::By::Anyone)
            .next()
            .is_none()
    );
}
