use super::*;
use crate::engine::{
    BuffEvent,
    battle::skill_tests::{alone, only, sp},
};
use crate::parts::node::Subject;

const HUANG: &str = "common_ resistance_01";
const TUYE: &str = "tuye_talent_01_end";

fn index(v: Value) -> Result<Arc<Index>, crate::stage::LoadError> {
    Log::load(|log| Index::read(Field::root(log, Path::new("effect_index.json"), &v))).map(Arc::new)
}

#[test]
fn a_water_attack_loads_both_break_effects() {
    DATA.0.load_enemy(&DATA.1, "enemy_1161_tidmag", 0).unwrap();
}

#[test]
fn a_dark_skill_loads_its_break_effect() {
    let mut input = super::super::ability_tests::input(&[("char_4102_threye", 1, (2, 2), 1)]);
    input.squad[0].skill = 0;
    input.squad[0].skill_level = 1;
    let run = Run::load(&DATA.0, "main_00-01", &DATA.1, &input).unwrap();
    assert!(run.breaks.contains_key("ep_break_dark"));
}

#[test]
fn a_prefab_supplies_the_effect_that_the_talent_table_lacks() {
    let mut input = super::super::ability_tests::input(&[("char_017_huang", 1, (2, 2), 1)]);
    input.squad[0].phase = 2;
    let load = |p| Run::load(&DATA.0, "main_00-01", p, &input);
    let err = load(&INDEXED).err().unwrap().to_string();
    assert!(err.contains(HUANG), "{err}");
    let mut run = load(&DATA.1).unwrap();
    let list = run.templates["huang_t_2"].lists[&BuffEvent::BuffTrigger].clone();
    run.initial = run.cap;
    let mut b = start(run);
    super::super::side_tests::advance_until(&mut b, |b| b.operators().next().is_some());
    let id = only(&b);
    let buff = b
        .enabled_buffs(id, "huang_t_2", crate::engine::By::Anyone)
        .next()
        .unwrap();
    let board = b.unit(id).buffs.board(buff.uid).unwrap().clone();
    assert_eq!(b.board(Some(&board)).text("effect"), Some(HUANG));
    let mut s = snapshot(&b, id);
    s.buff = Some(buff);
    let draws = b.random_trivial().drawn;
    assert!(list.node(1).execute(&mut b, Some(&board), BUFF, &mut s));
    assert_eq!(b.random_trivial().drawn, draws);
}

#[test]
fn an_empty_effect_does_not_skip_the_preceding_sp_grant() {
    let mut b = alone(super::super::ability_tests::SPOT, &[], |_| {});
    let id = only(&b);
    let list = read(
        &DATA.1,
        json!([
            node("modify_sp[trigger]", "/ON_BUFF_TRIGGER/0"),
            node("modify_sp[trigger]", "/ON_BUFF_TRIGGER/1")
        ]),
    )
    .unwrap();
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "sp", Number(2.));
    let before = sp(&b, id);
    let mut s = snapshot(&b, id);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(sp(&b, id), before + (2 << 32));
    assert!(b.game().unwrap().checked_result().unwrap().is_none());
}

#[test]
fn a_shared_template_checks_every_user_but_resolves_each_execution() {
    const NAME: &str = "legion_boxing_instance_kill";
    const KEY: &str = "a_missing_key";
    let empty = Blackboard::default();
    let mut named = Blackboard::default();
    named.put("effect", Text(KEY.into()));
    let load = |prefabs: &PrefabData, boards: [&Blackboard; 2]| {
        Log::load(|log| {
            let root = Path::new("data");
            let raw = BTreeMap::from([(NAME.to_owned(), TABLE.get(log, NAME)?.unwrap())]);
            let buffs = BuffTable::new(root);
            let breaks = BTreeMap::new();
            let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, prefabs));
            let user = User {
                log,
                file: Path::new(TEMPLATE),
                path: NAME,
            };
            for board in boards {
                t.read(&[(NAME, Subject { own: true })], board, user)?;
            }
            Ok(t.read[NAME].lists[&BuffEvent::BuffTrigger].clone())
        })
    };
    let mut indexed = PrefabData::open(Path::new("prefab_data")).unwrap();
    indexed.effects = Some(index(json!({"effects":{(KEY):[]}})).unwrap());
    for users in [[&empty, &named], [&named, &empty]] {
        let why = load(&DATA.1, users).unwrap_err().to_string();
        assert!(why.contains(KEY), "{why}");
        let list = load(&indexed, users).unwrap();
        let (mut b, id) = owner();
        let mut s = snapshot(&b, id);
        for board in users {
            let h = b.boards.insert(board.clone());
            assert_eq!(
                list.node(0).execute(&mut b, Some(&h), BUFF, &mut s),
                board.has("effect")
            );
        }
    }
}

#[test]
fn an_unknown_dynamic_effect_invalidates_the_battle_not_the_process() {
    let v = node("huang_t_2", "/ON_BUFF_TRIGGER/1");
    let mut unindexed = PrefabData::open(Path::new("prefab_data")).unwrap();
    unindexed.action_effects = None;
    for p in [&unindexed, &DATA.1, &INDEXED] {
        let list = read(p, json!([v])).unwrap();
        let (mut b, id) = owner();
        let board = b.boards.insert(Blackboard::default());
        let mut s = snapshot(&b, id);
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        let before = b.clone();
        for key in ["a_missing_key", "another_missing_key"] {
            b.write(Some(&board), "effect", Text(key.into()));
            assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
            assert!(matches!(b.game().unwrap().checked_result(),
                Err(crate::engine::BattleError::Effect { frame, key })
                    if key == "a_missing_key" && frame == b.fixed_frame_cnt()));
        }
        assert!(before.game().unwrap().checked_result().unwrap().is_none());
    }
}

#[test]
fn a_cosmetic_emitter_does_not_draw_or_allocate_a_battle_object() {
    let v = node("tuye_tal[atk_scale_up]", "/ON_BUFF_FINISH/0");
    let missing = read(&INDEXED, json!([v.clone()])).unwrap_err();
    assert!(missing.to_string().contains(TUYE));
    let list = read(&DATA.1, json!([v])).unwrap();
    let (mut b, id) = owner();
    let mut s = snapshot(&b, id);
    let counts = |b: &mut B| {
        (
            b.global_counter(),
            b.random_imp().drawn,
            b.random_trivial().drawn,
            b.map_random().drawn,
        )
    };
    let before = counts(&mut b);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(counts(&mut b), before);
}

#[test]
fn the_actions_index_only_licenses_verified_visual_tile_creation() {
    assert!(DATA.1.effects.is_none());
    let mut v: Value = serde_json::from_str(include_str!(
        "../../../../prefab_data/actions/effect_index.json"
    ))
    .unwrap();
    assert!(v["whitelist"]["enemy_10009_sggem"].is_array());
    v["effects"].as_object_mut().unwrap().remove("common_empty");
    assert!(index(v).unwrap_err().to_string().contains("common_empty"));
    let line = json!([node("create_line_effect", "/ON_BUFF_START/0")]);
    assert!(matches!(read(&INDEXED, line), Err(e) if e.to_string().contains("sources.json")));
    let request = node("akkord_s_2[aoe_damage]", "/ON_BUFF_START/2");
    let err = read(&INDEXED, json!([request])).unwrap_err();
    assert_eq!(err.failures().len(), 1);
    assert!(err.to_string().contains("akkord_skill_02_range_01"));
    shipped::Shipped::open()
        .projectile("projectile_angel")
        .unwrap();
    let mut tile = node("enemy_vtsk_skillRange", "/ON_BUFF_FINISH/0");
    tile["_effectKey"] = json!(TUYE);
    let finish = json!({"$type":"FinishSpecifiedTileHoldingEffect","_tileKeyRow":"","_tileKeyCol":"","_targetType":"TARGET","_effectKey":TUYE});
    read(&DATA.1, json!([tile])).unwrap();
    let mut unindexed = PrefabData::open(Path::new("prefab_data")).unwrap();
    unindexed.action_effects = None;
    let mut draws = tile.clone();
    let key = "enemy_dhtb_attack_1_hit_1";
    draws["_effectKey"] = json!(key);
    for (p, request, name) in [
        (&unindexed, tile, TUYE),
        (&DATA.1, draws, key),
        (&DATA.1, finish, TUYE),
    ] {
        let why = read(p, json!([request])).unwrap_err().to_string();
        assert!(
            why.contains("require effect_index.json") && why.contains(name),
            "{why}"
        );
    }
}

#[test]
fn a_missing_or_case_changed_key_is_not_a_successful_factory_call() {
    let (mut b, id) = owner();
    let mut s = snapshot(&b, id);
    s.modifier.target = Some(ObjectPtr::new(&b, id));
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "delta", Number(-1.));
    b.set_side_cost(PlayerSide::Default, 10);
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    for mut request in [
        node("tomimi_s_2[aoe_attack]", "/ON_OUTPUT_DAMAGE/1"),
        node("pedro_s2_buff", "/ON_BUFF_TRIGGER/3"),
        node(
            "enemy_duspfr_t[deadboom]",
            "/ON_BEFORE_TRY_SET_HP_ZERO/0/_failNodes/5",
        ),
        node(
            "enemy_duspfr_t[deadboom]",
            "/ON_BEFORE_TRY_SET_HP_ZERO/0/_failNodes/6",
        ),
    ] {
        let cost = b.game().unwrap().cost();
        let key = request["_effectKey"].as_str().unwrap().to_owned();
        let list = |p: &PrefabData| {
            read(p, json!([request,{"$type":"ModifyCost","_sourceType":"SOURCE","_blackboardKey":"delta"}])).unwrap()
        };
        assert!(b.run_actions(&list(&DATA.1), Some(&board), BUFF, &mut s));
        assert_eq!(b.game().unwrap().cost(), cost - 1);
        p.effects = Some(index(json!({"effects":{(key.clone()):null}})).unwrap());
        assert!(!b.run_actions(&list(&p), Some(&board), BUFF, &mut s));
        assert_eq!(b.game().unwrap().cost(), cost - 1);
        if key != key.to_lowercase() {
            request["_effectKey"] = json!(key.to_lowercase());
            let why = read(&DATA.1, json!([request])).unwrap_err().to_string();
            assert!(why.contains(&key.to_lowercase()), "{why}");
        }
    }
}
