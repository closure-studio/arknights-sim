//! Shipped environments in a battle of main_01-01, on the road of its row 3 and columns 4 and 5.
use super::*;
use crate::engine::{
    BlackboardValue as V, By, Flag,
    action::{ActionList, BUFF},
    edited_neighbours,
};
use crate::entity::card::TokenData;
use crate::parts::NODES;
use crate::parts::buff::BuffTable;
use crate::parts::node::{Templates, User};
use crate::parts::unit::PLAIN;
use crate::read::{LoadError, Log};
use crate::stage::{
    Run,
    prefab::shipped::{LEVEL_INPUTS, pick},
};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, sync::LazyLock};

pub(super) static DATA: LazyLock<GameData> =
    LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());

type Loaded = std::result::Result<(Env, Effects), LoadError>;
/// The managers of an environment without its executors.
pub(super) fn managers(key: &str, board: &[(&str, V)]) -> Loaded {
    // Some of them have several entries of a key.
    let bb = board
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()));
    let bb: Blackboard = bb.collect();
    let mut effects = Effects::default();
    let managers = Log::load(|log| {
        let kind = crate::stage::AssetKind::EnvSystem;
        let (file, scripts) = LEVEL_INPUTS.scripts(log, kind, key)?;
        let mut load = Load {
            key,
            ability: None,
            data: &DATA,
            p: &LEVEL_INPUTS,
            effects: &mut effects,
            bb: &bb,
        };
        let own = scripts.iter().filter_map(|script| {
            let read = crate::parts::find(ENV_MANAGERS, &script.name)?;
            Some((script, read))
        });
        every(own.map(|(script, read)| {
            let mut item = script.object(log, file)?;
            let manager = read(&mut item, &mut load)?;
            item.close();
            Ok(manager)
        }))
    })?;
    let env = Env {
        key: key.into(),
        side: BattleSide::Neutral,
        defaults: Blackboard::default(),
        input: bb,
        managers,
        executors: Vec::new(),
        release: None,
    };
    Ok((env, effects))
}
/// An operator on (3, 5) and one on the wall at (4, 5).
pub(super) fn neighbours(
    (env, effects): (Env, Effects),
    edit: impl FnOnce(&mut Run),
) -> (B, Id, Id) {
    edited_neighbours(|run| {
        run.templates.extend(effects.templates);
        Arc::make_mut(&mut run.stage.effects)
            .env
            .push(Arc::new(env));
        edit(run);
    })
}
/// The first `class` of a shipped template, with these fields.
pub(super) fn node(
    template: &str,
    class: &str,
    fields: &[(&str, Value)],
) -> std::result::Result<ActionList, LoadError> {
    event_node(template, None, class, fields)
}
fn event_node(
    template: &str,
    event: Option<&str>,
    class: &str,
    fields: &[(&str, Value)],
) -> std::result::Result<ActionList, LoadError> {
    static TABLE: LazyLock<Value> = LazyLock::new(|| {
        let file = std::fs::read("data/gamedata/battle/buff_template_data.json").unwrap();
        serde_json::from_slice(&file).unwrap()
    });
    let source = &TABLE[template];
    let from = event.map_or(source, |key| &source["eventToActions"][key]);
    let mut own = pick(from, class).unwrap().clone();
    for (field, value) in fields {
        assert!(own.get(field).is_some(), "{field}");
        own[field] = value.clone();
    }
    let raw = BTreeMap::from([("empty".to_owned(), TABLE["empty"].clone())]);
    let (buffs, breaks) = (BuffTable::new(&DATA.root), BTreeMap::new());
    let tables = (&buffs, &breaks);
    let mut t = Templates::new(NODES, &raw, tables, (&DATA.root, &LEVEL_INPUTS));
    Log::load(|log| {
        let (file, own) = (Path::new("template"), Value::Array(vec![own]));
        let user = User {
            log,
            file,
            path: template,
        };
        t.ability_actions(Field::root(log, file, &own), &Blackboard::default(), user)
    })
}
/// Whether the actions of a buff on `id` succeed, and what they write.
pub(super) fn run(b: &mut B, id: Id, list: &ActionList, board: &[(&str, V)]) -> (bool, Blackboard) {
    let mut own = Blackboard::default();
    for (key, value) in board {
        own.put(key, value.clone());
    }
    let own = b.boards.insert(own);
    let mut s = b.snapshot();
    let buff = crate::engine::Buff {
        key: "test".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.add_buff(id, Some(id), buff).unwrap();
    s.source = Some(id);
    s.target = Some(id);
    s.tile = b.root_tile(id);
    let done = b.run_actions(list, Some(&own), BUFF, &mut s);
    (done, b.board(Some(&own)).clone())
}

#[test]
fn b2x_trench_connects_only_along_walkable_directed_edges() {
    struct Watch;
    #[derive(Clone, Default)]
    struct Sent(Vec<(Grid, bool)>);
    impl Component for Watch {
        fn init(&self, b: &mut B, me: Part) {
            b.env_state(me).add(Sent::default());
        }
    }
    impl Executor for Watch {
        fn changed(&self, b: &mut B, me: Part, e: Change<'_>) {
            let attach = match e.name {
                "connected_trench_buff_attach" => true,
                "connected_trench_buff_detach" => false,
                name => panic!("unexpected trench status: {name}"),
            };
            b.env_state(me)
                .get_mut::<Sent>()
                .0
                .push((e.tile.unwrap(), attach));
        }
    }
    let key = "env_048_act55side_trench";
    let at = Grid { row: 3, col: 5 };
    let above = Grid { row: 4, col: 5 };
    let apart = Grid { row: 1, col: 3 };
    let attach = [(above, true), (at, true), (apart, false)];
    let detach = [(apart, false), (at, false), (above, false)];
    for (blocked, trap) in [(false, false), (true, false), (false, true)] {
        let mut effects = Effects::default();
        let mut board = Blackboard::default();
        board.put("tile.stun", V::Number(3.));
        let mut env =
            Log::load(|log| Env::read((&DATA, &LEVEL_INPUTS, &mut effects), log, key, board))
                .unwrap();
        env.executors.push((false, Arc::new(Watch)));
        let (mut b, operator, second) = neighbours((env, effects), |run| {
            if trap {
                run.squad[1].member.character = "trap_342_dsjhye".into();
            }
            run.stage.map.tile_mut(apart).key = "tile_trench".into();
            for (row, col, key) in [
                (4, 4, "tile_start"),
                (4, 5, "tile_trench"),
                (3, 5, "tile_trench"),
                (3, 6, "tile_end"),
            ] {
                let tile = run.stage.map.tile_mut(Grid { row, col });
                tile.key = key.into();
                tile.passable |= 1;
                tile.goes[0] = 15;
            }
            if blocked {
                run.stage.map.tile_mut(at).goes[0] &= !(1 << 1);
            }
        });
        assert_eq!(b.tile(at).board.number("stun"), Some(3.));
        let has = |b: &B| {
            b.enabled_buffs(operator, "act55side_trench_connected", By::Anyone)
                .next()
                .is_some()
        };
        let sent = |b: &B| b.env(key).unwrap().find::<Sent>().unwrap().0.clone();
        assert_eq!(has(&b), !blocked && !trap);
        assert_eq!(sent(&b)[..3], if blocked { detach } else { attach });
        if trap {
            assert_eq!(sent(&b)[3..], detach);
            b.finish_me(second, crate::engine::Reason::Withdraw);
            assert!(!has(&b));
            frames(&mut b, 1);
            assert!(has(&b));
            assert_eq!(sent(&b)[6..], attach);
        }
        b.remove_env(key);
        assert!(!has(&b));
    }
}

#[test]
fn only_the_shipped_scene_cover_is_visual_not_its_manager() {
    let (_, scripts) = Log::load(|log| {
        LEVEL_INPUTS.scripts(
            log,
            crate::stage::AssetKind::EnvSystem,
            "env_v066_mainline16_ctrl",
        )
    })
    .unwrap();
    let visual: Vec<_> = scripts
        .iter()
        .map(|s| s.name.as_str())
        .filter(|name| VISUAL_ENV.contains(name))
        .collect();
    assert_eq!(visual, ["EnvSceneEffectCoverTiles"]);
    assert!(scripts.iter().any(|s| s.name == "Mainline16Manager"));
}

#[test]
fn shadow_nodes_share_counts_and_escape_only_while_the_timer_lasts() {
    let (mut b, id, _) = edited_neighbours(|_| {});
    let at = b.root_tile(id).unwrap();
    let change = "Main16ChangeTileShadowViaRange";
    let stone = "fowstn_t[shadow_tile]";
    let add = event_node(stone, Some("ON_BUFF_START"), change, &[]).unwrap();
    let remove = event_node(stone, Some("ON_BUFF_FINISH"), change, &[]).unwrap();
    let escape = node("mcreep_t[attack_escape_shadow]", change, &[]).unwrap();
    let check = node(
        "mainline16_enemy_target_free[trigger]",
        "Main16CheckTargetInShadowStateTile",
        &[],
    )
    .unwrap();
    let range = [("range_id", V::String("0-1".into()))];
    assert!(!run(&mut b, id, &add, &range).0);
    assert!(!run(&mut b, id, &check, &[]).0);
    assert!(b.env(shadow::KEY).is_none());
    let env = Log::load(|log| {
        Env::read(
            (&DATA, &LEVEL_INPUTS, &mut Effects::default()),
            log,
            shadow::KEY,
            Blackboard::default(),
        )
    })
    .unwrap();
    b.create_env(Arc::new(env), None);
    assert!(run(&mut b, id, &add, &range).0);
    assert!(run(&mut b, id, &check, &[]).0);
    assert_eq!(b.tile(at).conditions, 256);
    assert!(run(&mut b, id, &escape, &[("times", V::Number(0.06))]).0);
    assert_eq!(b.tile(at).conditions, 1);
    assert!(run(&mut b, id, &add, &range).0); // off the diagonal: does not clear this timer
    frames(&mut b, 1);
    assert!(!run(&mut b, id, &check, &[]).0);
    frames(&mut b, 1);
    assert!(run(&mut b, id, &check, &[]).0);
    for want in [true, false] {
        assert!(run(&mut b, id, &remove, &range).0);
        assert_eq!(run(&mut b, id, &check, &[]).0, want);
    }
}

#[test]
fn shadow_occupation_and_board_center_distinguish_deployed_tiles() {
    let (mut b, id, _) = neighbours(managers(shadow::KEY, &[]).unwrap(), |_| {});
    let me = b.shadow_manager().unwrap();
    let add = event_node(
        "folchr_m0_t[shadow_tile]",
        Some("ON_BUFF_START"),
        "Main16ChangeTileShadowViaRange",
        &[],
    )
    .unwrap();
    for pos in ["bad", "(3,3)"] {
        let board = [
            ("range_id", V::String("0-1".into())),
            ("currentPos", V::String(pos.into())),
        ];
        assert!(run(&mut b, id, &add, &board).0);
    }
    let at = b.root_tile(id).unwrap();
    assert!(!b.in_shadow(me, at));
    assert!(b.in_shadow(me, Grid { row: 3, col: 3 }));
    b.finish_me(id, crate::engine::Reason::Withdraw);
    assert!(b.in_shadow(me, at));
    assert_eq!(b.tile(at).conditions, 256);
}

#[test]
fn shadow_area_includes_both_ends_or_changes_nothing() {
    let (mut b, id, _) = neighbours(managers(shadow::KEY, &[]).unwrap(), |_| {});
    let me = b.shadow_manager().unwrap();
    let width = b.map().width;
    for (col, inside) in [(width, false), (width - 1, true)] {
        let fields = [
            ("_beginPosition", serde_json::json!({"row": 1, "col": 1})),
            ("_endPosition", serde_json::json!({"row": 2, "col": col})),
        ];
        let add = node(
            "folchr_m1[revive]",
            "Main16ChangeTileShadowViaRange",
            &fields,
        )
        .unwrap();
        assert!(run(&mut b, id, &add, &[]).0);
        assert_eq!(b.in_shadow(me, Grid { row: 1, col: 1 }), inside);
        assert_eq!(
            b.in_shadow(
                me,
                Grid {
                    row: 2,
                    col: width as i32 - 1
                }
            ),
            inside
        );
    }
}

#[test]
fn shadow_record_time_alone_enables_the_level_deadline() {
    for enabled in [false, true] {
        let env = managers(
            shadow::KEY,
            &[("is_record_time", V::Number(if enabled { 1. } else { 0. }))],
        )
        .unwrap();
        let (mut b, _, _) = edited_neighbours(|run| run.stage.rules.max_play_time = 1.);
        assert!(b.user_fixed_play_time().0 > Fp::from(1));
        b.create_env(Arc::new(env.0), None);
        frames(&mut b, 1);
        assert_eq!(b.is_playing(), !enabled);
    }
}

#[test]
fn r4_b6_sleep_checks_the_live_effect_only_on_boss_boards() {
    let at = Grid { row: 1, col: 2 };
    let key = "env_act42side_level_ctrl";
    for boss in [false, true] {
        let board = [
            ("level", V::Number(if boss { 1. } else { 0. })),
            ("rect_1", V::String("(2,8),(7,12)|(1,2),(5,2)".into())),
        ];
        let (mut b, _, _) = neighbours(managers(key, &board).unwrap(), |run| {
            let tile = run.stage.map.tile_mut(at);
            tile.key = "tile_sleep_road".into();
            tile.passable = 3;
        });
        assert_eq!(b.tile(at).conditions == 16, boss);
        assert_eq!(b.tile(at).passable == 0, boss);
        assert!(b.extra_buildable(at, None));
        b.hold_tile_effect(at, "tile_end_special".into(), "tile_end_special".into());
        assert_eq!(b.extra_buildable(at, None), !boss);
    }
}

/// 31C4F40: nobody is the source, and only a derived one ends with the buff whose script gave it.
#[test]
fn a_script_of_an_environment_gives_a_buff_without_a_source() {
    let key = "env_act46side[no_skill]";
    for derived in [false, true] {
        let fields = [("_isDerivedBuff", Value::from(derived))];
        let give = node("env_act46side[banned]", "CreateNoSourceBuff", &fields).unwrap();
        let (mut b, id, _) = edited_neighbours(|r| {
            r.templates.entry("empty".into()).or_default();
        });
        let has = |b: &B, by| b.enabled_buffs(id, key, by).next().is_some();
        assert!(run(&mut b, id, &give, &[]).0);
        assert!(has(&b, By::Only(None)));
        assert!(b.unit(id).has(Flag::SkillNotActivatable));
        let parent = b.enabled_buffs(id, "test", By::Anyone).next().unwrap();
        b.remove_buff(parent);
        assert_eq!(has(&b, By::Anyone), !derived);
        let mut s = b.snapshot();
        assert!(!b.run_actions(&give, None, BUFF, &mut s));
    }
}
/// 32F6578 asks for the class of the unit, which the data of its card tells here.
#[test]
fn a_script_of_an_environment_knows_a_rally_point_from_another_device() {
    let ask = node("enemy_mhrors_clean_area", "IsRallyPoint", &[]).unwrap();
    for rally in [None, Some(false), Some(true)] {
        let (mut b, id, _) = edited_neighbours(|_| {});
        let data = b.character(id).data;
        let own = |rally| TokenData { rally, ..PLAIN };
        Arc::make_mut(&mut b.running_game().run).squad[data].token = rally.map(own);
        assert_eq!(run(&mut b, id, &ask, &[]).0, rally == Some(true));
        // 32F66BC: its mode is the other category, which a unit of another class can have too.
        let mode = ("_checkIsInRallyPointMode", Value::from(true));
        let waits = node("enemy_mhrors_clean_area", "IsRallyPoint", &[mode]).unwrap();
        assert!(!run(&mut b, id, &waits, &[]).0);
        b.character_mut(id).category = 2;
        assert_eq!(run(&mut b, id, &waits, &[]).0, rally == Some(true));
    }
}

/// 335A450, 2888570 and 2889948: only the asked area comes back, at once and with a device a second later.
#[test]
fn an_area_that_a_boss_level_hides_comes_back_by_its_number() {
    let key = "env_act42side_level_ctrl";
    let (one, two) = (Grid { row: 1, col: 2 }, Grid { row: 2, col: 8 });
    let number = |key, value| (key, V::Number(value));
    let show = node("hlctrl_a[show_next]", "Act42SideShownMapHiddenArea", &[]).unwrap();
    for boss in [true, false] {
        let board = [
            number("level", if boss { 1. } else { 0. }),
            ("rect_1", V::String("(1,2),(1,2)".into())),
            ("rect_2", V::String("(2,8),(2,8)".into())),
        ];
        let (mut b, id, _) = neighbours(managers(key, &board).unwrap(), |_| {});
        let before = [one, two].map(|at| b.tile(at).conditions);
        assert_eq!(before == [16; 2], boss);
        assert_eq!(run(&mut b, id, &show, &[number("rect_index", 1.)]).0, boss);
        assert!(!run(&mut b, id, &show, &[number("rect_index", 3.)]).0);
        assert!(!run(&mut b, id, &show, &[]).0);
        if boss {
            assert_eq!(b.tile(two).conditions, 16);
            let own = b.tile(one);
            assert_ne!(own.conditions, 16);
            assert!(own.passable != 0);
            // Whatever has changed them within the second is undone.
            b.tile_mut(one).conditions = 256;
            frames(&mut b, 25);
            assert_eq!(b.tile(one).conditions, 256);
            frames(&mut b, 10);
            assert_ne!(b.tile(one).conditions, 256);
        }
    }
}
#[test]
fn fever_ensure_creates_the_manager_once_without_a_buff_owner() {
    let key = "env_033_fever";
    let ensure = node("fever_ensure", "EnsureFeverSystem", &[]).unwrap();
    let (env, _) = managers(key, &[]).unwrap();
    let (mut b, id, _) = edited_neighbours(|r| {
        Arc::make_mut(&mut r.stage.effects)
            .on_demand
            .insert(key.into(), Arc::new(env));
    });
    let mut s = b.snapshot();
    assert!(b.env(key).is_none());
    assert!(b.run_actions(&ensure, None, BUFF, &mut s));
    let uid = b.env(key).unwrap().uid;
    assert_eq!(b.fever(key), Some((false, false)));
    assert!(b.change_fever(key, id, Some(Fp::from(450))));
    assert!(b.run_actions(&ensure, None, BUFF, &mut s));
    assert_eq!(b.env(key).unwrap().uid, uid);
    assert_eq!(b.fever(key), Some((true, false)));
    let wrong = node(
        "fever_ensure",
        "EnsureFeverSystem",
        &[("_feverKey", Value::from("env_007_act27side"))],
    )
    .unwrap();
    assert!(!b.run_actions(&wrong, None, BUFF, &mut s));
}

#[test]
fn amoris_adds_fever_by_owner_even_if_the_field_says_source() {
    let key = "env_033_fever";
    let (env, _) = managers(key, &[]).unwrap();
    let (base, id, _) = edited_neighbours(|r| {
        Arc::make_mut(&mut r.stage.effects)
            .on_demand
            .insert(key.into(), Arc::new(env));
    });
    for fields in [vec![], vec![("_sourceType", Value::from("BUFF_SOURCE"))]] {
        let add = node("amoris_t_2[fever]", "AddFeverBySourceIfNotFull", &fields).unwrap();
        let mut b = base.clone();
        let mut s = b.snapshot();
        assert!(!b.run_actions(&add, None, BUFF, &mut s));
        assert!(b.env(key).is_none());
        s.buff = Some(crate::engine::BuffId { target: id, uid: 0 });
        assert!(b.run_actions(&add, None, BUFF, &mut s));
        assert!(b.change_fever(key, id, Some(Fp::from(447))));
        assert_eq!(b.fever(key), Some((false, false)));
        let mut board = Blackboard::default();
        board.put("cnt", V::Number(3.));
        let board = b.boards.insert(board);
        assert!(b.run_actions(&add, Some(&board), BUFF, &mut s));
        assert_eq!(b.fever(key), Some((true, false)));
    }
}

pub(super) fn frames(b: &mut B, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
