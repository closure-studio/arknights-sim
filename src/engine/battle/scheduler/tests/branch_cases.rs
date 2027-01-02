use super::*;
use crate::engine::scheduler::summon::{
    Delayed, FixedSpawn, Npc, Path as Birth, RouteSpawn, RuntimeSpawn,
};
use crate::entity::cursor::{At, Slot};
use crate::stage::{map::MotionMode, route::RouteData};

const SLIME: &str = "enemy_1007_slime";
fn phases(file: &str, name: &str) -> Vec<Fragment> {
    let file = Path::new("data/gamedata/levels").join(file);
    Log::load(|log| {
        let level = log.json(&file)?;
        let rows = Field::root(log, &file, &level["branches"][name]["phases"]);
        rows.items()?
            .map(|f| {
                let mut p = f.object()?;
                Ok(Fragment {
                    pre_delay: p.float("preDelay")?,
                    actions: p
                        .get("actions")?
                        .items()?
                        .map(read_action)
                        .collect::<crate::read::Result<_>>()?,
                })
            })
            .collect()
    })
    .unwrap()
}
fn with_branch(rows: Vec<Fragment>) -> Run {
    let mut main = spawn();
    main.pre_delay = 1000.;
    let mut r = one(main);
    r.stage.routes.extra = vec![r.stage.routes.level[2].clone(); 32];
    r.stage.branches.insert("test".into(), rows);
    r
}
#[test]
fn route_only_branch_defers_its_enemy_lookup_to_birth() {
    let rows = phases(
        "activities/act53side/level_act53side_ex07.json",
        "rabbit_hole_route",
    );
    let mut b = start(with_branch(rows), DriverMode);
    let (route, key) = b.branch_route(MAIN, "test", 0).unwrap();
    assert_eq!(&*key, "enemy_10221_agporc");
    assert!(!b.critical_pause());
    assert!(
        b.spawn_with_route(MAIN, &key, route, &RouteSpawn::default())
            .is_none()
    );
    assert!(b.critical_pause());
}

fn phase(mut a: Action) -> Fragment {
    a.route_index = 0;
    Fragment {
        pre_delay: 0.,
        actions: vec![a],
    }
}

#[test]
fn branch_cursor_is_shared_but_random_choices_do_not_consume_it() {
    let rows = phases(
        "activities/act13side/level_act13side_ex08.json",
        "bldkgt_bldbld",
    );
    let mut b = start(with_branch(rows), DriverMode);
    for _ in 0..2 {
        assert!(b.scheduler(MAIN).branch_ready("test", false));
    }
    assert!(b.branch_route(MAIN, "test", 99).is_none());
    let mut seen = BTreeSet::new();
    for _ in 0..4 {
        let p = b.pick_phase(MAIN, "test", Pick::Random(true)).unwrap();
        assert!(seen.insert(b.action_data(&p.actions[0]).route_index));
    }
    let p = b.pick_phase(MAIN, "test", Pick::Next(false)).unwrap();
    assert_eq!(b.action_data(&p.actions[0]).route_index, 5);
    b.scheduler_mut(MAIN).allow_summon = false;
    assert!(!b.start_branch(MAIN, "test", Pick::Next(false), false));
    assert!(b.start_branch(MAIN, "test", Pick::Random(true), true));
    assert_eq!(b.scheduler(MAIN).blockers["test"], 1);
    for _ in 0..2 {
        assert!(b.pick_phase(MAIN, "test", Pick::Next(false)).is_some());
    }
    assert!(!b.scheduler(MAIN).branch_ready("test", false));
    assert!(b.scheduler(MAIN).branch_ready("test", true));
    assert!(b.pick_phase(MAIN, "test", Pick::Next(true)).is_some());
}

#[test]
fn unity_choice_refreshes_the_original_pack_before_filtering_the_hidden_winner() {
    let file = "obt/roguelike/ro5/level_rogue5_b-9-c.json";
    let row = phases(file, "dysuib_relic_branch").remove(0);
    let mut b = start(with_branch(vec![]), DriverMode);
    let p = b.make_phase(row);
    let mut random = b.random_imp().clone();
    let first = &p.actions[0];
    b.action_mut(first).hidden_group = Some("off".into());
    let picked = b.refresh_phase(&p, |total| {
        assert!(total >= 10.);
        5. + 0.000005
    });
    let indices = |b: &B, v: &[ActionRef]| {
        v.iter()
            .map(|a| b.action_data(a).route_index)
            .collect::<Vec<_>>()
    };
    assert_eq!(indices(&b, &picked), [7, 8, 9]);
    assert_eq!(b.random_imp().next(), random.next());
    let queue = b.expand(MAIN, picked, 0., true);
    assert_eq!(
        queue
            .iter()
            .map(|a| b.action_data(&a.action).route_index)
            .collect::<Vec<_>>(),
        // 2A3C3AC LegacySort swaps the equal-time pair after the hidden winner is removed.
        [9, 8]
    );
    let next = b.refresh_phase(&p, |_| 5.1);
    assert_eq!(indices(&b, &next), [10, 11, 12]);
    assert!(!b.action_data(first).valid);
}

#[test]
fn dynamic_counts_are_raw_and_whole_phase_spawns_have_one_serial() {
    let mut rows = phases(
        "activities/act53side/level_act53side_sub-1-4.json",
        "agbmes_branch",
    );
    let mut b = start(with_branch(rows.clone()), DriverMode);
    for a in &mut rows[0].actions {
        a.hidden_group = Some("off".into());
    }
    let p = b.make_phase(rows.remove(0));
    let work = branch::deal_phase(MAIN, p, None, None, true);
    assert_eq!(b.scheduler(MAIN).total, 1);
    b.start_battle_coroutine(None, work);
    assert_eq!(b.scheduler(MAIN).total, 23);
    let opts = RouteSpawn {
        managed: true,
        summon: true,
        ..Default::default()
    };
    let ids = b
        .spawn_branch_phase(MAIN, "test", Some(SLIME), &opts)
        .unwrap();
    assert_eq!(ids.len(), 11);
    assert!(ids.iter().all(|&id| b.enemy(id).options.serial == 1));
    let sc = b.scheduler(MAIN);
    assert_eq!((&sc.wave_enemies, &sc.final_enemies), (&ids, &ids));
    assert_eq!((sc.serial, sc.total), (1, 23));
}

#[test]
fn phase_timer_then_half_second_slices_and_skip_observe_distinct_clocks() {
    let mut row = phase(spawn());
    row.pre_delay = 5.;
    let mut b = start(with_branch(vec![row.clone()]), DriverMode);
    let p = b.make_phase(row);
    let a = p.actions[0].clone();
    let timer: branch::BlockTimer = Arc::new(|b| if b.fixed_frame_cnt() < 6 { 0.1 } else { 0. });
    b.start_battle_coroutine(None, branch::deal_phase(MAIN, p, None, Some(timer), false));
    b.action_mut(&a).valid = false;
    for _ in 0..155 {
        tick(&mut b);
    }
    assert_eq!(b.scheduler(MAIN).serial, 0);
    tick(&mut b);
    assert_eq!(b.scheduler(MAIN).serial, 1);
    assert!(b.scheduler(MAIN).wave_enemies.is_empty());
    assert_eq!(b.scheduler(MAIN).final_enemies.len(), 1);
    b.scheduler_mut(MAIN).skip_branch = true;
    assert!(b.start_branch(MAIN, "test", Pick::Random(false), true));
    assert_eq!(b.scheduler(MAIN).serial, 1);
    b.scheduler_mut(MAIN).skip_branch = false;
    tick(&mut b);
    assert_eq!(b.scheduler(MAIN).serial, 2);
    // 2A3C57C yields the executor itself; remove the key only on its normal return.
    assert_eq!(b.scheduler(MAIN).blockers["test"], 1);
    tick(&mut b);
    assert!(b.scheduler(MAIN).blockers.is_empty());
}

#[test]
fn direct_routes_host_runtime_array_and_npc_have_distinct_membership() {
    let mut b = start(with_branch(vec![phase(spawn())]), DriverMode);
    let p = RouteSpawn {
        managed: true,
        summon: true,
        ..Default::default()
    };
    let host = b
        .spawn_branch_route(MAIN, "test", 0, Pick::Next(true), None, &p)
        .unwrap();
    let route = b.stage().routes.extra[0].clone().unwrap();
    let data = b.stage().routes.get(&route).data.clone();
    let (start, end, mode) = (data.start, data.end, data.mode);
    let z = b
        .spawn_with_host_route(MAIN, SLIME, route, Some(host), &p, None)
        .unwrap();
    assert_eq!(b.enemy(z).host_uid, b.instance_uid(host));
    b.tile_mut(start).highland = true;
    let a = b
        .spawn_runtime(
            MAIN,
            SLIME,
            RuntimeSpawn {
                host: Some(host),
                start,
                end,
                mode,
                wait: 2.,
                offset: 0.1,
                avoid_highland: true,
                custom: None,
                grant: None,
                spawn: p.clone(),
            },
        )
        .unwrap();
    let r = b.stage().routes.runtime[&3].clone();
    assert_ne!(b.stage().routes.get(&r).data.spawn_offset, (0., 0.));
    assert_eq!(b.stage().routes.get(&r).data.checkpoints[1].time, 2.);
    assert_eq!(b.runtime_route(3, RouteData::new(mode, start, end)), r);
    assert!(b.stage().routes.get(&r).data.checkpoints.is_empty());
    let extra = b.runtime_extra_route(start, (*data).clone());
    assert_eq!(
        b.runtime_extra_route(start, RouteData::new(mode, start, start)),
        extra
    );
    assert_eq!(b.stage().routes.get(&extra).data.end, start);
    b.spawn_array(MAIN, SLIME, Some(host), (*data).clone(), &p, None);
    let spec = b.scheduler(MAIN).enemy(SLIME).unwrap().spec.clone();
    let entry = b.scheduler(MAIN).enemy(SLIME).unwrap().entry.clone();
    let npc = || Npc {
        alias: Some("guest"),
        start,
        end,
        mode,
        harmless: true,
        always_killed: false,
        random_offset: true,
    };
    let guest = b
        .spawn_npc(MAIN, SLIME, npc(), |key, level| {
            assert_eq!((key, level), (SLIME, 0));
            Some((entry, (*spec).clone()))
        })
        .unwrap();
    assert_eq!(
        b.cursor(b.move_cursor(guest)).data.checkpoints[1]
            .time
            .to_bits(),
        0x4f000000
    );
    assert!(
        b.spawn_npc(MAIN, SLIME, npc(), |_, _| panic!("alias was cached"))
            .is_some()
    );
    let sc = b.scheduler(MAIN);
    assert_eq!(sc.wave_enemies, [host]);
    assert_eq!(sc.final_enemies, [host, z, a]);
    assert_eq!((sc.total, sc.serial), (1, 6));
}

#[test]
fn fixed_direction_spends_one_serial_per_angle_without_registration() {
    let mut r = with_branch(vec![]);
    let i = r.stage.enemies.position(SLIME).unwrap();
    r.enemies[i].class = DATA
        .1
        .enemy(&Log::default(), "enemy_5010_catrdg")
        .unwrap()
        .class
        .clone();
    let mut b = start(r, DriverMode);
    let route = b.stage().routes.extra[0].clone().unwrap();
    let host = b
        .spawn_with_route(MAIN, SLIME, route, &RouteSpawn::default())
        .unwrap();
    b.spawn_fixed(
        MAIN,
        SLIME,
        FixedSpawn {
            host,
            mode: MotionMode::Walk,
            harmless: false,
            always_killed: false,
            offset: 0.,
            angles: (0., 90.),
            count: 2,
        },
    );
    let sc = b.scheduler(MAIN);
    assert!(sc.wave_enemies.is_empty() && sc.final_enemies.is_empty());
    assert_eq!(sc.serial, 3);
    let dirs: Vec<_> = b
        .tables()
        .of_type(true)
        .iter()
        .filter_map(|&id| {
            b.unit(id)
                .own
                .find::<crate::parts::unit::followers::Direction>()
                .map(|d| d.0)
        })
        .collect();
    assert_eq!(dirs[0], (-1., 0.));
    assert!(dirs[1].0.abs() < crate::math::EPS && dirs[1].1 == -1.);
}

struct Track(Arc<Mutex<Vec<&'static str>>>);
impl GameMode for Track {
    fn on_spawn_summoned_enemy(&self, _: &mut B) {
        self.0.lock().unwrap().push("start")
    }
    fn on_spawn_summoned_enemy_finished(&self, _: &mut B) {
        self.0.lock().unwrap().push("finish")
    }
    fn on_summoned_enemy_spawned(&self, b: &mut B, host: Option<I>, id: I) {
        assert_eq!(b.enemy(id).host_uid, b.instance_uid(host.unwrap()));
        assert_eq!(b.enemy(id).cursor_index(), 2);
        self.0.lock().unwrap().push("spawned");
    }
}
#[test]
fn delayed_paths_capture_progress_and_have_asymmetric_cancellation() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut b = start(with_branch(vec![]), Track(log.clone()));
    let route = b.stage().routes.extra[0].clone().unwrap();
    let host = b
        .spawn_with_route(MAIN, SLIME, route.clone(), &RouteSpawn::default())
        .unwrap();
    let at = At {
        id: host,
        slot: Slot::Main,
    };
    b.cursor_mut(at).index = 2;
    let from = b.root_tile(host).unwrap();
    let position = b.enemy(host).map_position();
    let cb = log.clone();
    let follow = Birth::Follow {
        mask: 3,
        skip: false,
        index: None,
        callback: Some(Arc::new(move |_, _| cb.lock().unwrap().push("callback"))),
    };
    let parameters = Birth::Parameters { mask: 3 };
    let runtime = Birth::Runtime {
        start: from,
        end: from,
        mode: MotionMode::Fly,
        wait: 0.,
    };
    let begin = |b: &mut B, path| {
        let p = Delayed {
            host,
            key: SLIME.into(),
            path,
            position,
            offset: Some(Fp::from(0)),
            delay: Fp::from(0),
            stop_on_death: true,
            harmless: false,
            managed: true,
            dont_block_wave: false,
            grant: None,
        };
        b.delay_summon(MAIN, p);
    };
    let mut detour = b.clone();
    let diverted = detour.runtime_route(0, RouteData::new(MotionMode::Walk, from, from));
    assert!(detour.try_swap_route(host, diverted));
    begin(&mut detour, parameters.clone());
    begin(&mut detour, follow.clone());
    assert!(detour.restore_route(host));
    detour.cursor_mut(at).index = 3;
    tick(&mut detour);
    let summoned = &detour.scheduler(MAIN).wave_enemies;
    assert_eq!(summoned.len(), 2);
    for &child in summoned {
        let c = detour.cursor(detour.move_cursor(child));
        assert_eq!(c.index, 2);
        assert_eq!(
            detour.stage().routes.get(&c.route).data.end,
            detour.stage().routes.get(&route).data.end
        );
    }
    assert_eq!(detour.cursor(detour.move_cursor(summoned[0])).route, route);
    log.lock().unwrap().clear();
    begin(&mut b, parameters.clone());
    begin(&mut b, follow.clone());
    assert_eq!(*log.lock().unwrap(), ["start", "start"]);
    b.cursor_mut(at).index = 3;
    tick(&mut b);
    assert_eq!(
        *log.lock().unwrap(),
        [
            "start", "start", "spawned", "finish", "callback", "spawned", "finish"
        ]
    );
    let sc = b.scheduler(MAIN);
    assert_eq!(sc.wave_enemies.len(), 2);
    let second = sc.wave_enemies[1];
    assert_eq!(b.cursor(b.move_cursor(sc.wave_enemies[0])).route, route);
    assert_ne!(b.cursor(b.move_cursor(second)).route, route);
    assert!(b.enemy(second).options.dont_count);
    log.lock().unwrap().clear();
    for path in [parameters, follow, runtime] {
        begin(&mut b, path);
    }
    b.scheduler_mut(MAIN).allow_summon = false;
    tick(&mut b);
    assert_eq!(
        *log.lock().unwrap(),
        ["start", "start", "start", "finish", "finish"]
    );
    assert_eq!(b.scheduler(MAIN).serial, 4);
    assert!(b.stage().routes.runtime.contains_key(&4));
}
