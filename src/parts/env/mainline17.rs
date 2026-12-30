//! Mainline17Manager 2941940: a summon reserves its original tile until ON_UNIT_FINISH.
use super::*;
use crate::engine::scheduler::summon::{RouteSpawn, RuntimeSpawn};
use crate::parts::target::tile::Options;
use crate::stage::map::MotionMode;

struct Controller(Arc<Summons>);

pub(in crate::parts) struct Summons {
    key: String,
    cap: i32,
    tiles: Options,
    mode: MotionMode,
    spawn: RouteSpawn,
    wait: f32,
    offset: f32,
    buffs: Vec<Arc<BuffData>>,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let mut fields = o.get("_tileOptions")?.object()?;
    fields.serialized();
    let tiles = Options::read(&mut fields)?;
    fields.close();
    let mode = match o.number("_motionMode", &[("WALK", 0), ("FLY", 1)])? {
        0 => MotionMode::Walk,
        1 => MotionMode::Fly,
        _ => return Err(o.reject("_motionMode", Data("require WALK or FLY"))),
    };
    let rules = Summons {
        key: o.string("_enemyKey")?.into(),
        cap: o.whole("_maxTileNum")?,
        tiles,
        mode,
        spawn: RouteSpawn {
            harmless: o.truth("_unharmful")?,
            always_killed: o.truth("_alwaysCountAsKilled")?,
            summon: true,
            ..RouteSpawn::default()
        },
        wait: o.real("_waitTime")?,
        offset: o.real("_offset")?,
        buffs: load.buffs(o, "_buffsToEnemy")?,
    };
    Ok(Arc::new(Controller(Arc::new(rules))))
}

#[derive(Clone)]
struct Field {
    me: Part,
    rules: Arc<Summons>,
    boundary: Option<[i32; 4]>,
    cap: i32,
    reserved: Vec<(Grid, Id)>,
}

impl Field {
    // 29419DC: only the unregistered boss manager advances beyond the first valid rectangle.
    fn first(board: &Blackboard) -> Option<[i32; 4]> {
        for i in 0..board.entries().len() / 4 {
            let keys =
                ["min_col", "max_col", "min_row", "max_row"].map(|s| format!("boundary_{s}_{i}"));
            if !keys.iter().all(|k| board.has(k)) {
                break;
            }
            let bounds @ [left, right, bottom, top] = keys.map(|k| board.int(&k).unwrap_or(-1));
            if left >= 0 && bottom >= 0 && left <= right && bottom <= top {
                return Some(bounds);
            }
        }
        None
    }
    fn reserved(&self, at: Grid) -> bool {
        self.reserved.iter().any(|&(tile, _)| tile == at)
    }
    // 294237C, 2943000. Firewall stages still require Mainline17BossManager at load.
    fn available(&self, b: &B, options: &Options, at: Grid) -> bool {
        options.accepts(b, at)
            && !self.reserved(at)
            && self.boundary.is_none_or(|[left, right, bottom, top]| {
                (bottom..=top).contains(&at.row) && (left..=right).contains(&at.col)
            })
            && b.bottom(at).is_none()
            && !b.enemies_on(at).iter().any(|&id| b.alive(id))
    }
}

impl Component for Controller {
    fn init(&self, b: &mut B, me: Part) {
        let system = b.environment(me.uid).unwrap();
        let boundary = Field::first(b.board(Some(&system.board)));
        b.env_state(me).add(Field {
            me,
            rules: self.0.clone(),
            boundary,
            cap: self.0.cap,
            reserved: vec![],
        });
        // 2943170. The environment owns both the listener and the reservations.
        b.env_listen(
            me.uid,
            BattleEvent::UnitFinish,
            Arc::new(move |b, (target, _)| {
                if let Some(id) = target.filter(|&id| b.is_enemy(id)) {
                    b.env_state(me)
                        .get_mut::<Field>()
                        .reserved
                        .retain(|&(_, enemy)| enemy != id);
                }
            }),
        );
    }
}
impl Manager for Controller {
    // 2941E64
    fn trigger(
        &self,
        b: &mut B,
        me: Part,
        _: Option<&str>,
        source: Option<Id>,
        board: Option<&BoardRef>,
    ) {
        let Some(source) = source else { return };
        let spawned = self.0.summon(b, me, source, board);
        if board.is_some() {
            b.write(
                board,
                "value",
                BlackboardValue::Number(if spawned { 1. } else { 0. }),
            );
        }
    }
}
// 336B1CC: the same field handles both whole-map and explicit tile requests.
pub(in crate::parts) fn manager(b: &B) -> Option<(Part, Arc<Summons>)> {
    let state = b.env("env_v073_mainline17_ctrl")?.find::<Field>()?;
    Some((state.me, state.rules.clone()))
}

impl Summons {
    // 2942064: max_cnt persists; enemy_key only overrides this request.
    fn summon(&self, b: &mut B, me: Part, source: Id, board: Option<&BoardRef>) -> bool {
        if let Some(cap) = board.and_then(|h| b.board(Some(h)).int("max_cnt")) {
            b.env_state(me).get_mut::<Field>().cap = cap;
        }
        let state = b.environment(me.uid).unwrap().find::<Field>().unwrap();
        let cap = state.cap.max(0) as usize;
        let mut tiles: Vec<_> = b
            .all_tiles()
            .filter(|&at| state.available(b, &self.tiles, at))
            .collect();
        let count = tiles.len();
        if count > cap {
            b.random_imp().shuffle(&mut tiles, count);
            tiles.truncate(cap);
        }
        self.spawn_tiles(b, me, source, board, tiles, cap)
    }

    // 2942BD4 filters again before spawning; only the reservation check is per spawn.
    pub(in crate::parts) fn spawn_tiles(
        &self,
        b: &mut B,
        me: Part,
        source: Id,
        board: Option<&BoardRef>,
        mut tiles: Vec<Grid>,
        count: usize,
    ) -> bool {
        if tiles.is_empty() || count == 0 {
            return false;
        }
        let key = board
            .and_then(|h| b.board(Some(h)).text("enemy_key"))
            .unwrap_or(&self.key)
            .to_owned();
        if key.is_empty() {
            return false;
        }
        let state = b.environment(me.uid).unwrap().find::<Field>().unwrap();
        tiles.retain(|&at| state.available(b, &self.tiles, at));
        let mut any = false;
        for start in tiles.into_iter().take(count) {
            if b.env_state(me).get::<Field>().reserved(start) {
                continue;
            }
            let Some((end, _)) = b.nearest_endpoint(start, false, self.mode, true) else {
                continue;
            };
            let request = RuntimeSpawn {
                host: Some(source),
                start,
                end,
                mode: self.mode,
                wait: self.wait,
                offset: self.offset,
                avoid_highland: false,
                custom: None,
                grant: None,
                spawn: self.spawn.clone(),
            };
            let Some(id) = b.spawn_runtime(MAIN, &key, request) else {
                continue;
            };
            for buff in &self.buffs {
                let values = board.map_or_else(
                    || buff.join(&Blackboard::default()),
                    |h| buff.join(b.board(Some(h))),
                );
                b.create_buff((id, Some(source)), buff, values, None, None);
            }
            b.env_state(me)
                .get_mut::<Field>()
                .reserved
                .push((start, id));
            any = true;
        }
        any
    }
}

#[test]
fn b5_mucow_uses_the_first_available_box_tiles_without_the_map_cap() {
    use super::tests::{managers, neighbours, node, run};
    use crate::engine::BlackboardValue as V;
    let key = "env_v073_mainline17_ctrl";
    let env = managers(key, &[]).unwrap();
    let (b, source, _) = neighbours(env, |_| {});
    let action = node("enemy_mucow_t", "SummonEnemyToTilesByMainline17", &[]).unwrap();
    let tiles = b.footprint("x-4", b.grid(source), b.unit(source).direction);
    let field = b.env(key).unwrap().find::<Field>().unwrap();
    let available: Vec<_> = tiles
        .into_iter()
        .filter(|&at| field.available(&b, &field.rules.tiles, at))
        .collect();
    assert!(available.len() >= 2);
    for count in [0, 1, 2] {
        let mut b = b.clone();
        let input = [
            ("max_cnt", V::Number(count as f32)),
            ("enemy_key", V::String("enemy_1000_gopro".into())),
        ];
        assert_eq!(run(&mut b, source, &action, &input).0, count != 0);
        let state = b.env(key).unwrap().find::<Field>().unwrap();
        assert_eq!(state.cap, field.cap);
        let reserved: Vec<_> = state.reserved.iter().map(|&(at, _)| at).collect();
        assert_eq!(reserved, available[..count]);
    }
}

#[test]
fn b3_rift_an_unnamed_event_returns_the_summon_result_but_a_direct_trigger_does_not() {
    use super::tests::{managers, neighbours, node, run};
    use crate::engine::BlackboardValue as V;
    let env = managers("env_v073_mainline17_ctrl", &[]).unwrap();
    let (mut b, source, _) = neighbours(env, |_| {});
    // No available tiles: the event writes zero instead of the incoming success value.
    let event = node("trap_rift_t", "TriggerEnvSystem", &[]).unwrap();
    let direct = node(
        "trap_rift_t",
        "TriggerEnvSystem",
        &[("_triggerWithEvent", false.into())],
    )
    .unwrap();
    let input = [("max_cnt", V::Number(0.)), ("value", V::Number(1.))];
    let (ok, board) = run(&mut b, source, &event, &input);
    assert!(!ok);
    assert_eq!(board.number("value"), Some(0.));
    let (ok, board) = run(&mut b, source, &direct, &input);
    assert!(ok);
    assert_eq!(board.number("value"), Some(1.));
    assert!(
        node(
            "trap_rift_t",
            "TriggerEnvSystem",
            &[("_eventName", 1.into())]
        )
        .is_err()
    );
}

#[test]
fn b3_rift_queues_the_requested_loop_bit_after_the_same_murad_intro() {
    use crate::stage::prefab::shipped::LEVEL_INPUTS;
    let run = crate::stage::Run::load(
        &super::tests::DATA,
        "main_17-03",
        &LEVEL_INPUTS,
        &Default::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut b = B::new(0);
    b.start_game(run.into());
    let source = b.bottom(Grid { row: 3, col: 3 }).unwrap();
    let key = "env_v073_mainline17_ctrl";
    b.trigger_unit_env(key, None, source, None);
    let (_, id) = b.env(key).unwrap().find::<Field>().unwrap().reserved[0];
    assert_eq!(b.unit_key(id), "enemy_10211_murad");
    for (key, looping) in [("Idle_2", true), ("Move_2", false)] {
        let mut b = b.clone();
        assert!(b.play_animation(id, "Idle", true));
        assert!(b.play_animation(id, key, true));
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(&*play.face.name, "Start");
        assert!(play.face.markers.is_empty());
        let duration = play.face.duration;
        b.tick_animation(id, duration);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(&*play.face.name, "Idle");
        assert_eq!(play.clip.looping, looping);
    }
}

#[test]
fn b3_mainline17_reserves_the_spawn_tile_until_finish_and_keeps_the_cap() {
    use super::tests::{managers, neighbours};
    use crate::engine::{BlackboardValue as V, Reason};
    let key = "env_v073_mainline17_ctrl";
    let bounds = [
        ("boundary_min_col_0", 5.),
        ("boundary_max_col_0", 7.),
        ("boundary_min_row_0", 3.),
        ("boundary_max_row_0", 3.),
    ];
    let env = managers(key, &bounds.map(|(k, v)| (k, V::Number(v)))).unwrap();
    let (mut b, source, _) = neighbours(env, |_| {});
    let mut board = Blackboard::default();
    board.put("enemy_key", V::String("enemy_1000_gopro".into()));
    board.put("max_cnt", V::Number(2.));
    let h = b.boards.insert(board);
    let trigger = |b: &mut B| {
        b.trigger_unit_env(key, Some(""), source, Some(&h));
        b.board(Some(&h)).number("value").unwrap()
    };
    let reserved = |b: &B| {
        b.env(key)
            .unwrap()
            .find::<Field>()
            .unwrap()
            .reserved
            .clone()
    };
    let mut sibling = b.clone();
    assert_eq!(trigger(&mut b), 1.);
    let pairs = reserved(&b);
    assert_eq!(
        pairs.iter().map(|(at, _)| at.col).collect::<Vec<_>>(),
        [6, 7]
    );
    assert_eq!(b.enemy(pairs[0].1).host_uid, b.instance_uid(source));
    assert_eq!(trigger(&mut b), 0.);
    assert!(reserved(&sibling).is_empty());
    for (_, id) in pairs {
        b.finish_me(id, Reason::Withdraw);
    }
    assert!(reserved(&b).is_empty());
    b.remove_board_key(&h, "max_cnt");
    sibling.remove_board_key(&h, "max_cnt");
    assert_eq!(trigger(&mut b), 1.);
    assert_eq!(reserved(&b).len(), 2);
    let mut random = sibling.random_imp().clone();
    let mut cols = [6, 7];
    random.shuffle(&mut cols, 2);
    assert_eq!(trigger(&mut sibling), 1.);
    let only = reserved(&sibling);
    assert_eq!(only.len(), 1);
    assert_eq!(only[0].0.col, cols[0]);
    assert_eq!(
        sibling.random_imp().range_int(0, 100000),
        random.range_int(0, 100000)
    );
}
