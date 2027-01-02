mod branch_cases;
mod nodes;
use super::*;
use crate::engine::battle::side_tests::{DATA, advance_until};
use crate::engine::{GameMode, PlayerSide, Reason};
use crate::read::{Field, Log};
use crate::stage::{Run, schedule::read_action};
use std::path::Path;
use std::sync::Mutex;

fn run() -> Run {
    Run::load(&DATA.0, "main_00-01", &DATA.1, &Default::default()).unwrap()
}
fn start(mut r: Run, mode: impl GameMode + 'static) -> B {
    r.operations.clear();
    let mut b = B::with_game_mode(Arc::new(mode), 0, 0);
    b.start_game(Arc::new(r));
    b
}
fn spawn() -> Action {
    Action {
        key: Some("enemy_1007_slime".into()),
        route_index: 2,
        ..Default::default()
    }
}
fn one(a: Action) -> Run {
    let mut r = run();
    r.stage.waves = vec![Wave {
        fragments: vec![Fragment {
            pre_delay: 0.,
            actions: vec![a],
        }],
        ..Default::default()
    }];
    r
}
fn tick(b: &mut B) {
    b.on_tick(|_, _| {});
}
fn read(name: &str, w: usize, f: usize) -> Vec<Action> {
    let dir = if name == "lt_tr02" {
        "obt/legion/lttr".into()
    } else {
        format!("activities/{}", name.split('_').next().unwrap())
    };
    let file = Path::new("data/gamedata/levels")
        .join(dir)
        .join(format!("level_{name}.json"));
    Log::load(|log| {
        let level = log.json(&file)?;
        let actions = &level["waves"][w]["fragments"][f]["actions"];
        Field::root(log, &file, actions)
            .items()?
            .map(read_action)
            .collect()
    })
    .unwrap()
}

/// Q18: 3 and 12 have no shipped main or branch row. Tutorial uses the story executor.
#[test]
fn shipped_action_slots_are_selected_after_unpacking() {
    let run = run();
    let executors = run.stage.schedule.executors;
    for (name, w, f, expected) in [
        ("act18d3_09", 0, 0, &[0, 1, 5][..]),
        ("act42side_ex08", 2, 0, &[4, 8]),
        ("act1enemyduel_02a", 0, 0, &[6]),
        ("act34side_09", 0, 3, &[7]),
        ("lt_tr02", 0, 0, &[2, 9]),
        ("act21mini_01", 0, 0, &[10]),
        ("act54side_04", 0, 0, &[11]),
    ] {
        let actions = read(name, w, f);
        for &kind in expected {
            let a = actions.iter().find(|a| a.action_type == kind).unwrap();
            assert!(
                a.valid && !a.not_count_in_total && !a.use_extra_route && a.extra_meta.is_none()
            );
            assert!(executors.get(kind as usize).is_some(), "{name} slot {kind}");
        }
    }
    let empty = read("act1arkhub_solo_1_3", 0, 0).remove(34);
    assert_eq!(empty.action_type, 13);
    assert!(executors.get(13).is_none());
    for kind in [3, 12] {
        assert!(executors.get(kind).is_some());
    }
}

#[test]
fn preprocessing_uses_all_four_candidates_and_removes_the_losing_packs() {
    let actions = read("act1enemyduel_02a", 0, 0);
    let mut waves = vec![Wave {
        fragments: vec![Fragment {
            pre_delay: 0.,
            actions,
        }],
        ..Default::default()
    }];
    let mut b = B::new(1); // First draw 45.49 / 124 selects the empty key.
    let before = b.random_imp().clone().next();
    (run().stage.schedule.pre)(&mut b, &mut waves, None);
    assert_eq!(b.random_imp().clone().next(), before);
    let g1 = |a: &&Action| a.random_group.as_deref() == Some("g1");
    let rows = &waves[0].fragments[0].actions;
    assert_eq!(
        rows.iter().filter(g1).map(|a| a.weight).collect::<Vec<_>>(),
        [100, 8, 8, 8]
    );
    let packs = rows
        .iter()
        .filter(g1)
        .skip(1)
        .filter_map(|a| a.random_pack.clone())
        .collect::<Vec<_>>();
    let random = crate::parts::find(
        crate::parts::PREPROCESSORS,
        "RandomGroupSchedulerPreprocessor",
    )
    .unwrap();
    random(&mut b, &mut waves, None);
    let rows = &waves[0].fragments[0].actions;
    assert!(
        !rows
            .iter()
            .any(|a| g1(&a) || a.random_pack.as_ref().is_some_and(|p| packs.contains(p)))
    );
}

#[test]
fn draws_before_removing_shared_packs_and_empty_winners() {
    let row = |group: &str, pack: &str, weight, key: Option<&str>| Action {
        key: key.map(Arc::from),
        random_group: Some(group.into()),
        random_pack: Some(pack.into()),
        weight,
        ..spawn()
    };
    let mut waves = vec![Wave {
        fragments: vec![Fragment {
            pre_delay: 0.,
            actions: vec![
                row("a", "shared", 10, Some("winner")),
                row("a", "shared", 0, Some("lose")),
                row("b", "shared", 10, Some("deleted")),
                row("b", "other", 0, Some("also_deleted")),
                row("c", "empty", 10, None),
                row("c", "", 0, Some("other")),
                row("", "empty", 0, Some("follower")),
                Action {
                    action_type: 4,
                    ..Default::default()
                },
                row("", "", 0, Some("kept")),
            ],
        }],
        ..Default::default()
    }];
    let mut b = B::new(1);
    let mut rng = b.random_imp().clone();
    for _ in 0..3 {
        rng.uniform_with_weight(&[10., 0.]);
    }
    crate::parts::find(
        crate::parts::PREPROCESSORS,
        "RandomGroupSchedulerPreprocessor",
    )
    .unwrap()(&mut b, &mut waves, None);
    assert_eq!(b.random_imp().next(), rng.next());
    let rows = &waves[0].fragments[0].actions;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key.as_deref(), Some("kept"));
}

struct DriverMode;
impl GameMode for DriverMode {
    fn sub_schedulers(&self, _: &mut B) -> Vec<Input> {
        vec![
            Input {
                index: 2,
                necessary: true,
                ..Default::default()
            };
            2
        ]
    }
    fn sub_preprocessor(&self, _: &mut B, s: Sid) -> Preprocess {
        assert_eq!(s, 2);
        |_, waves, s| {
            assert_eq!(s, Some(2));
            waves.push(Wave::default());
        }
    }
    fn on_wave_will_start(&self, b: &mut B, w: &WaveRef) {
        b.wave_mut(w).pre_delay = 0.;
    }
    fn on_wave_will_finish(&self, b: &mut B, w: &WaveRef) {
        b.wave_mut(w).post_delay = 0.;
    }
    fn final_schedule(&self, _: &mut B, s: Sid) -> Routine {
        assert!(matches!(s, MAIN | 2));
        Routine::new(|_| Step::Done)
    }
}
#[test]
fn reset_asks_the_main_factory_and_a_necessary_sub_holds_the_win() {
    let mut r = run();
    r.stage.waves = vec![Wave::default()];
    let mut b = start(r, DriverMode);
    assert_eq!(b.game().unwrap().driver.slots.len(), 2);
    assert_eq!(b.scheduler(2).waves.len(), 1);
    let sc = b.scheduler_mut(2);
    sc.counts = ledger::Counts {
        finished: 8,
        killed: 7,
        valid_finished: 6,
        valid_killed: 5,
        missed: 4,
    };
    b.reset_scheduler(Input {
        index: 2,
        ..Default::default()
    });
    let sc = b.scheduler(2);
    assert!(sc.waves.is_empty());
    assert_eq!(sc.serial, 131072);
    assert_eq!(
        sc.counts,
        ledger::Counts {
            killed: 7,
            ..Default::default()
        }
    );
    for _ in 0..5 {
        tick(&mut b);
    }
    assert_eq!(b.scheduler(MAIN).completed_waves, 1);
    assert!(b.is_playing());
    b.start_scheduler(2);
    tick(&mut b);
    assert!(b.is_playing());
    tick(&mut b);
    assert_eq!(b.game().unwrap().result(), Some(GameResult::Win));
}

#[test]
fn invalidation_and_skip_observe_the_counter_not_a_join() {
    let mut row = spawn();
    row.auto_preview_route = true;
    let mut b = start(one(row), DriverMode);
    let hook: Listener = Arc::new(|b, (_, arg)| {
        let Arg::Action(a) = arg else { panic!() };
        if b.fixed_frame_cnt() == 1 {
            b.action_mut(&a).valid = false;
        } else {
            b.action_mut(&a).valid = true;
            b.action_mut(&a).action_type = 5;
            b.action_mut(&a).key = Some("enemy_1007_slime".into());
        }
    });
    let calls = Arc::new(Mutex::new(Vec::new()));
    let save = calls.clone();
    let info: Listener = Arc::new(move |b, _| save.lock().unwrap().push(b.fixed_frame_cnt()));
    b.events.listen(BattleEvent::BeforeAction, false, &hook);
    b.events.listen(BattleEvent::EnemyInfo, false, &info);
    for _ in 0..10 {
        tick(&mut b);
    }
    assert_eq!(*calls.lock().unwrap(), [10]);
    let action = b.scheduler(MAIN).queue[1].action.clone();
    b.action_mut(&action).block_fragment = true;
    b.scheduler_mut(MAIN).skip_current_wave();
    b.action_done(MAIN, &action);
    assert_eq!(b.scheduler(MAIN).blocking, -1);
}

#[test]
fn queue_compensation_is_once_per_action_and_uses_the_build_snapshot() {
    let mut a = spawn();
    a.count = 2;
    a.interval = 5.;
    a.block_fragment = true;
    let mut r = one(a);
    r.stage.waves[0].fragments[0].pre_delay = 10.;
    let i = r.stage.enemies.position("enemy_1007_slime").unwrap();
    let p = Arc::make_mut(&mut r.stage.enemies.0[i].prefab);
    p.only_on_start = false;
    p.delay = 0.5;
    let mut b = start(r, DriverMode);
    tick(&mut b);
    let sc = b.scheduler(MAIN);
    assert_eq!(sc.blocking, 2);
    assert_eq!(sc.queue[0].action, sc.queue[1].action);
    assert_eq!((sc.queue[0].time, sc.queue[1].time), (9.5, 14.5));
    assert_eq!(
        sc.snapshot.fragment_start,
        b.user_fixed_play_time().0 + Fp::from(10)
    );
}

#[test]
fn uncounted_and_unmanaged_deaths_have_the_same_empty_lists_but_different_counts() {
    for (excluded, expected) in [(true, 0), (false, 1)] {
        let mut a = spawn();
        a.managed_by_scheduler = excluded;
        a.not_count_in_total = excluded;
        let mut b = start(one(a), DriverMode);
        tick(&mut b);
        let id = b.enemies().next().unwrap().0;
        let sc = b.scheduler(MAIN);
        assert_eq!(sc.total, expected);
        assert!(sc.wave_enemies.is_empty() && sc.final_enemies.is_empty());
        b.finish_me(id, Reason::HpZero);
        let c = b.scheduler(MAIN).counts;
        assert_eq!(
            [
                c.finished,
                c.killed,
                c.valid_finished,
                c.valid_killed,
                c.missed
            ],
            [expected, expected, expected, expected, 0]
        );
    }
}
#[test]
fn marks_and_reservations_preserve_order_and_membership_multiplicity() {
    let mut a = spawn();
    a.count = 2;
    let mut b = start(one(a), DriverMode);
    tick(&mut b);
    tick(&mut b);
    let [a, z] = b.scheduler(MAIN).wave_enemies.as_slice() else {
        panic!()
    };
    let (a, z) = (*a, *z);
    let sc = b.scheduler_mut(MAIN);
    sc.track_next(a, 1);
    sc.track_next(z, 2);
    sc.track_next(a, 3);
    sc.track_specific(a, 3);
    sc.track_specific(z, 3);
    sc.track_specific(a, 3);
    sc.completed_waves = 3;
    sc.finish_current_wave(false);
    b.merge_reservations(MAIN);
    assert_eq!(b.scheduler(MAIN).wave_enemies, [a, z, z, a]);
    b.mark_enemy_killed(MAIN, a, false);
    let sc = b.scheduler(MAIN);
    assert_eq!(sc.wave_enemies, [z, z, a]);
    assert_eq!(sc.final_enemies, [a, z]);
    b.mark_enemy_killed(MAIN, a, true);
    let sc = b.scheduler_mut(MAIN);
    assert_eq!(sc.wave_enemies, [z, z]);
    assert_eq!(sc.final_enemies, [z]);
    assert_eq!((sc.counts.finished, sc.counts.killed), (1, 1));
    sc.add_total(-1);
    sc.add_total(0);
    sc.add_total(2);
    assert_eq!(sc.total, 4);
}
#[test]
fn empty_wave_retimes_shared_reservations_and_missing_phase_alerts() {
    struct Automatic;
    impl GameMode for Automatic {
        fn allow_manual_tick(&self, _: &B) -> bool {
            false
        }
    }
    let mut b = start(one(spawn()), Automatic);
    b.fixed_update(false, false);
    b.fixed_update(false, false);
    let sc = b.scheduler_mut(MAIN);
    let id = sc.wave_enemies[0];
    sc.track_next(id, 1);
    sc.finish_current_wave(false);
    sc.track_all(2);
    sc.completed_waves += 1;
    b.merge_reservations(MAIN);
    assert!(b.scheduler(MAIN).wave_enemies.is_empty());
    b.scheduler_mut(MAIN).completed_waves += 1;
    b.merge_reservations(MAIN);
    assert_eq!(b.scheduler(MAIN).wave_enemies, [id]);
    assert!(
        b.spawn_branch_phase(MAIN, "missing", None, &Default::default())
            .is_none()
    );
    assert_eq!(
        b.game().unwrap().driver.critical.as_deref(),
        Some("missing")
    );
    let frame = b.fixed_frame_cnt();
    b.fixed_update(false, false);
    assert_eq!(b.fixed_frame_cnt(), frame);
    b.fixed_update(false, true);
    assert_eq!(b.fixed_frame_cnt(), frame + 1);
}
#[test]
fn a_disabled_summon_spends_a_serial_and_only_the_executor_has_a_completion() {
    let mut b = start(one(spawn()), DriverMode);
    b.scheduler_mut(MAIN).allow_summon = false;
    let mut row = spawn();
    row.use_extra_route = true;
    let a = b.new_action(row);
    let callback: Done = Arc::new(|b, _| b.scheduler_mut(MAIN).blocking = 41);
    let work = b.dispatch_action(MAIN, a, Some(callback));
    b.start_battle_coroutine(None, work);
    assert_eq!(
        (b.scheduler(MAIN).serial, b.scheduler(MAIN).blocking),
        (1, 41)
    );
    assert!(b.game().unwrap().driver.critical.is_none());
}
#[test]
fn the_preview_waits_for_recycle_before_finishing_its_block() {
    let mut row = spawn();
    row.action_type = 1;
    row.block_fragment = true;
    let mut b = start(one(row), DriverMode);
    tick(&mut b);
    let sc = b.scheduler(MAIN);
    assert_eq!(sc.blocking, 2);
    assert_eq!(sc.queue.len(), 2);
    assert!(b.enemies().next().is_none());
    advance_until(&mut b, |b| b.scheduler(MAIN).blocking == 1);
    assert!(b.fixed_frame_cnt() > 11);
    advance_until(&mut b, |b| b.scheduler(MAIN).blocking == 0);
    assert_eq!(b.scheduler(MAIN).serial, 0);
}
#[test]
fn route_preview_crosses_both_teleport_points_before_recycling() {
    use crate::engine::ObjectPtr;
    use crate::entity::cursor::{At, Slot};

    let mut r = Run::load(&DATA.0, "act21side_05", &DATA.1, &Default::default()).unwrap();
    let mut fragment = r.stage.waves[0].fragments.remove(3);
    fragment.actions.truncate(1);
    assert!(fragment.actions[0].auto_preview_route);
    let index = fragment.actions[0].route_index as usize;
    r.stage.waves = vec![Wave {
        fragments: vec![fragment],
        ..Default::default()
    }];
    let route = r.stage.routes.level[index].clone().unwrap();
    let data = r.stage.routes.get(&route).data.clone();
    let entry = data.checkpoints[2].position.center();
    let (x, y) = data.checkpoints[5].position.center();
    for (enabled, offset) in [(false, 0.), (true, 0.), (true, 0.25)] {
        let mut run = r.clone();
        run.stage.waves[0].fragments[0].actions[0].auto_preview_route = enabled;
        let mut b = start(run, DriverMode);
        if offset != 0. {
            let mut changed = (*data).clone();
            changed.checkpoints[5].reach_offset.1 = offset;
            let shifted = b.generate_route(changed);
            b.routes_mut().level[index] = Some(shifted);
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let copies = seen.clone();
        let notice: Listener = Arc::new(move |b, (id, _)| {
            copies.lock().unwrap().push(ObjectPtr::new(b, id.unwrap()));
        });
        b.events.listen(BattleEvent::PreviewCreated, false, &notice);
        if !enabled {
            advance_until(&mut b, |b| b.enemies().next().is_some());
            assert!(seen.lock().unwrap().is_empty());
            continue;
        }
        advance_until(&mut b, |_| seen.lock().unwrap().len() == 2);
        let previews = seen.lock().unwrap().clone();
        let id = previews[0].lock(&b).unwrap();
        let at = At {
            id,
            slot: Slot::Main,
        };
        assert!(b.any_unit(id).is_none());
        advance_until(&mut b, |b| b.route_preview(id).position == entry);
        let mut fork = b.clone();
        fork.tick_cursor(at, fork.delta_play_time_fp(), true);
        assert_eq!(fork.cursor(at).index, 3);
        assert!(fork.route_preview(id).disappeared);
        assert!(!b.route_preview(id).disappeared);
        fork.tick_cursor(at, fork.delta_play_time_fp(), true);
        assert_eq!(fork.cursor(at).index, 5);
        assert!(!fork.route_preview(id).disappeared);
        assert_eq!(fork.route_preview(id).position, (x, y + offset));
        assert_eq!(b.route_preview(id).position, entry);
        tick(&mut b);
        if offset != 0. {
            // With node centering off, GetNextDirection crosses both points in this tick.
            assert_eq!(b.cursor(at).index, 6);
            assert_eq!(
                b.route_preview(id).position,
                (x, y + offset - 8. * b.delta_play_time())
            );
        }
        advance_until(&mut b, |b| {
            b.route_preview(id).position == data.end.center()
        });
        advance_until(&mut b, |b| previews.iter().all(|p| p.lock(b).is_none()));
        assert_eq!(previews[0].lock(&fork), Some(id));
        assert_eq!(seen.lock().unwrap().len(), 2);
    }
}

// 5B6792C reads the serialized bit, not the constructor default at 4435C14.
#[test]
fn a_spawn_can_count_without_ever_blocking_a_wave() {
    let file = Path::new("data/gamedata/levels/obt/main/level_main_00-01.json");
    let log = Log::default();
    let level = log.json(file).unwrap();
    let row = &level["waves"][0]["fragments"][1]["actions"][1];
    for (flag, expected) in [(None, 0), (Some(false), 0), (Some(true), 1)] {
        let mut input = row.clone();
        if let Some(flag) = flag {
            input["managedByScheduler"] = flag.into();
        } else {
            input
                .as_object_mut()
                .unwrap()
                .remove("managedByScheduler")
                .unwrap();
        }
        let a = read_action(Field::root(&log, file, &input)).unwrap();
        assert_eq!(a.count, 1);
        let mut b = start(one(a), DriverMode);
        advance_until(&mut b, |b| b.enemies().next().is_some());
        let id = b.enemies().next().unwrap().0;
        let sc = b.scheduler(MAIN);
        assert_eq!(sc.wave_enemies, vec![id; expected]);
        assert_eq!(sc.final_enemies, vec![id; expected]);
        b.reach_exit(id, false);
        assert_eq!(b.scheduler(MAIN).counts.finished, 1);
    }
}

// 26D345C reads the result again at each module, but emits the original argument.
#[test]
fn nested_finish_visits_only_live_units_before_stopping_the_driver() {
    use crate::engine::battle::finish::ModuleEvent;
    use crate::stage::GridPosition;
    use GameResult::{Lose, Win};
    static ORDER: Mutex<Vec<&str>> = Mutex::new(Vec::new());
    struct Nested;
    impl GameMode for Nested {
        fn on_game_over(&self, _: &mut B, result: &mut GameResult) {
            ORDER
                .lock()
                .unwrap()
                .push(if *result == Win { "win" } else { "lose" });
        }
        fn tile_event(&self, b: &mut B, p: GridPosition, event: ModuleEvent) {
            let ModuleEvent::Over(result) = event else {
                return;
            };
            if p.row == 0 && p.col == 0 {
                ORDER.lock().unwrap().push("tile");
                if result == Win {
                    b.finish_game(Lose, true, None);
                }
            }
        }
        fn game_over_animation(&self, b: &mut B, id: I) {
            assert_eq!(b.scheduler(MAIN).wave_enemies, [id]);
            ORDER
                .lock()
                .unwrap()
                .push(if b.scheduler(MAIN).handle.is_some() {
                    "live"
                } else {
                    "again"
                });
        }
    }
    let mut b = start(
        one(Action {
            count: 2,
            ..spawn()
        }),
        Nested,
    );
    advance_until(&mut b, |b| b.scheduler(MAIN).wave_enemies.len() == 2);
    let gone = b.scheduler(MAIN).wave_enemies[0];
    b.finish_me(gone, Reason::HpZero);
    assert!(b.tables().all().contains(&gone));
    b.add_module(|b, event| {
        assert!(matches!(event, ModuleEvent::Over(Lose)));
        assert!(b.scheduler(MAIN).handle.is_none());
        assert!(b.scheduler(MAIN).state == State::NotStarted);
        ORDER.lock().unwrap().push("module");
    });
    for event in [BattleEvent::StateChanged, BattleEvent::GameOver] {
        let listener: Listener = Arc::new(|b, (_, arg)| {
            assert!(!b.is_playing());
            ORDER.lock().unwrap().push(match arg {
                Arg::GameResult(Some(Lose)) => "lost",
                Arg::GameResult(Some(Win)) => "won",
                Arg::State(_) => "state",
                _ => panic!(),
            });
        });
        b.events.listen(event, false, &listener);
    }
    b.finish_game(Win, true, None);
    assert_eq!(
        *ORDER.lock().unwrap(),
        [
            "win", "tile", "lose", "tile", "live", "module", "state", "lost", "again", "module",
            "won"
        ]
    );
}

#[test]
fn two_departures_on_one_frame_settle_only_after_the_last_one() {
    let mut b = start(
        one(Action {
            count: 2,
            ..spawn()
        }),
        crate::engine::DefaultGameMode,
    );
    advance_until(&mut b, |b| b.scheduler(MAIN).wave_enemies.len() == 2);
    let ids = b.scheduler(MAIN).wave_enemies.clone();
    let ends = Arc::new(Mutex::new(Vec::new()));
    let seen = ends.clone();
    let listener: Listener = Arc::new(move |b, _| {
        let c = b.scheduler(MAIN).counts;
        seen.lock()
            .unwrap()
            .push((b.game().unwrap().result(), c.finished, c.killed, c.missed));
    });
    b.events.listen(BattleEvent::GameOver, false, &listener);
    let frame = b.fixed_frame_cnt();
    b.reach_exit(ids[0], false);
    assert!(b.is_playing());
    b.finish_me(ids[1], Reason::HpZero);
    assert_eq!(b.fixed_frame_cnt(), frame);
    advance_until(&mut b, |b| !b.is_playing());
    assert_eq!(*ends.lock().unwrap(), [(Some(GameResult::Win), 2, 1, 1)]);
}

#[test]
fn an_empty_wave_and_an_empty_fragment_have_distinct_resume_points() {
    for (waves, first) in [
        (vec![], 2),
        (vec![Wave::default()], 5),
        (
            vec![Wave {
                fragments: vec![Fragment {
                    pre_delay: 10.,
                    actions: vec![],
                }],
                ..Default::default()
            }],
            6,
        ),
    ] {
        let mut r = run();
        r.stage.waves = waves;
        let mut b = start(r, crate::engine::DefaultGameMode);
        advance_until(&mut b, |b| !b.is_playing());
        assert_eq!(b.fixed_frame_cnt(), first);
    }
}

#[test]
fn a_harmless_combination_is_not_a_valid_kill_on_exit() {
    for combo in [false, true] {
        let mut a = spawn();
        a.unharmful_and_killed = combo;
        let mut b = start(one(a), DriverMode);
        tick(&mut b);
        let id = b.enemies().next().unwrap().0;
        assert_eq!(b.enemy(id).unharmful, combo);
        b.enemy_mut(id).unharmful = true;
        let life = b.game().unwrap().life_point();
        b.reach_exit(id, false);
        let c = b.scheduler(MAIN).counts;
        assert_eq!(
            (c.killed, c.valid_killed, c.missed),
            (i32::from(combo), 0, 1)
        );
        assert_eq!(b.game().unwrap().life_point(), life);
    }
    let stage = run();
    let book = &stage.stage.handbooks["enemy_3001_upeopl"];
    assert_eq!(book.valid_count("camp_r_03"), Some(-1));
    assert_eq!(book.valid_count(""), None);
}

#[test]
fn wiring_boss_checkpoint_uses_shipped_wave_indices_and_restores_once() {
    use crate::{
        entity::cursor::{At, Slot},
        parts::checkpoint::Point,
    };
    let file = Path::new("data/gamedata/levels/activities/act6bossrush/level_bossrush6_02.json");
    let waves = Log::load(|log| {
        let json = log.json(file)?;
        crate::stage::schedule::waves(Field::root(log, file, &json["waves"]))
    })
    .unwrap();
    let mut r = one(spawn());
    r.stage.schedule = crate::stage::schedule::definitions(5).unwrap();
    r.stage.waves = waves
        .into_iter()
        .enumerate()
        .map(|(i, w)| Wave {
            advanced_wave_tag: w.advanced_wave_tag,
            fragments: if i == 0 {
                r.stage.waves[0].fragments.clone()
            } else {
                vec![]
            },
            pre_delay: if i == 0 { 0. } else { 0.1 },
            ..Default::default()
        })
        .collect();
    let mut b = B::new(0);
    b.start_game(Arc::new(r));
    tick(&mut b);
    let id = b.enemies().next().unwrap().0;
    let mode = b.mode.clone();
    assert_eq!(mode.boss_waves(&b), Some((1, &[0, 3, 6][..])));
    let at = At {
        id,
        slot: Slot::Main,
    };
    let mut point = b.cursor(at).points[0].data;
    point.kind = 9;
    point.time = 1.;
    b.cursor_mut(at).points[0] = Point::new(point);
    let class = b.cursor(at).points[0].class;
    class.begin(&mut b, at, 0);
    assert!(!b.scheduler(MAIN).wave_enemies.contains(&id));
    assert!(!class.reached(&b.here(at, 0)));
    for _ in 0..60 {
        tick(&mut b);
        if b.scheduler(MAIN).wave == 3 {
            break;
        }
        assert!(!b.scheduler(MAIN).wave_enemies.contains(&id));
    }
    assert_eq!(b.scheduler(MAIN).wave, 3);
    assert_eq!(
        b.scheduler(MAIN)
            .wave_enemies
            .iter()
            .filter(|&&e| e == id)
            .count(),
        1
    );
    assert!(class.reached(&b.here(at, 0)));
}

#[test]
fn waiting_and_boss_checkpoints_observe_frozen_epochs_and_live_progress() {
    use crate::{
        entity::cursor::{At, Slot},
        parts::checkpoint::Point,
    };
    struct Boss;
    impl GameMode for Boss {
        fn boss_waves(&self, b: &B) -> Option<(i32, &[i32])> {
            Some((b.scheduler(MAIN).completed_waves, &[3, 5, 7]))
        }
        fn track_boss_recycle(&self, b: &mut B, id: I, wave: i32) {
            assert!(b.enemy(id).options.dont_count);
            assert_eq!(wave, 7);
        }
    }
    let mut b = start(one(spawn()), Boss);
    tick(&mut b);
    let id = b.enemies().next().unwrap().0;
    let at = At {
        id,
        slot: Slot::Main,
    };
    let mut data = b.cursor(at).points[0].data;
    for (kind, time, base) in [(3, 32., 11), (4, 155., 2)] {
        data.kind = kind;
        data.time = time;
        let c = b.cursor_mut(at);
        c.snapshot.fragment_start = Fp::from(11);
        c.snapshot.wave_start = Fp::from(2);
        c.points[0] = Point::new(data);
        let mut here = b.here(at, 0);
        let class = here.cursor.points[0].class;
        here.player_time = Fp::from(base) + Fp::from_float(time) - Fp::from_raw(1);
        assert!(!class.reached(&here));
        here.player_time = here.player_time + Fp::from_raw(1);
        assert!(class.reached(&here));
    }
    data.kind = 9;
    data.time = 5.;
    b.cursor_mut(at).points[0] = Point::new(data);
    let class = b.cursor(at).points[0].class;
    class.begin(&mut b, at, 0);
    assert!(!b.enemy(id).unharmful);
    assert_eq!(b.scheduler(MAIN).counts.finished, 1);
    b.scheduler_mut(MAIN).completed_waves = 2;
    assert!(!class.reached(&b.here(at, 0)));
    b.scheduler_mut(MAIN).completed_waves = 3;
    assert!(class.reached(&b.here(at, 0)));
}

#[test]
fn timed_release_polls_even_on_the_last_resume_and_leaves_the_final_list() {
    struct Poll;
    impl GameMode for Poll {
        fn wave_not_finished(&self, b: &mut B, _: bool) -> Option<bool> {
            b.scheduler_mut(MAIN).add_total(1);
            None
        }
        fn on_wave_will_finish(&self, b: &mut B, w: &WaveRef) {
            b.wave_mut(w).post_delay = 2.;
        }
    }
    let mut r = one(spawn());
    r.stage.waves[0].max_time_waiting_for_next_wave = 0.1;
    r.stage.waves.push(Wave::default());
    let mut b = start(r, Poll);
    let finish: Listener = Arc::new(|b, (_, arg)| {
        assert_eq!(arg, Arg::Delay(2.));
        assert!(b.scheduler(MAIN).post_delay);
    });
    b.events.listen(BattleEvent::WaveWillFinish, false, &finish);
    advance_until(&mut b, |b| b.scheduler(MAIN).post_delay);
    let sc = b.scheduler(MAIN);
    assert_eq!(sc.total, 4);
    assert_eq!(sc.final_enemies.len(), 1);
    assert!(sc.wave_enemies.is_empty());
}

struct Instant;
impl GameMode for Instant {
    fn recycle_to_finish(&self) -> bool {
        false
    }
    fn on_unit_registered(&self, b: &mut B, id: I) {
        if b.is_enemy(id) {
            let action = b.enemy(id).options.action.clone().unwrap();
            assert_eq!(action, b.scheduler(MAIN).queue[0].action);
            b.action_mut(&action).dont_block_wave = true;
        }
    }
}
#[test]
fn born_sees_the_action_but_cannot_change_the_cached_wave_decision() {
    use crate::engine::battle::{lifecycle_tests::instant_kill, talent_tests::passive};
    let mut r = one(spawn());
    let i = r.stage.enemies.position("enemy_1007_slime").unwrap();
    let kill = instant_kill().but("_targetType", serde_json::json!("BUFF_OWNER"));
    let combat = &mut r.enemies[i].combat;
    combat.commons = vec![combat.passive(passive(
        "kills",
        crate::engine::BuffEvent::OwnerPostBorn,
        vec![kill],
    ))];
    crate::engine::battle::node_tests::learn(&mut r);
    let mut dead = start(r, Instant);
    tick(&mut dead);
    let id = dead.enemies().next().unwrap().0;
    assert!(!dead.alive(id));
    assert!(dead.scheduler(MAIN).wave_enemies.is_empty());
    assert!(dead.scheduler(MAIN).final_enemies.is_empty());
    let mut b = start(one(spawn()), Instant);
    tick(&mut b);
    let id = b.enemies().next().unwrap().0;
    assert_eq!(b.scheduler(MAIN).wave_enemies, [id]);
    b.reach_exit(id, false);
    assert!(b.scheduler(MAIN).final_enemies.is_empty());
    assert_eq!(b.scheduler(MAIN).counts.missed, 1);
    assert_eq!(
        b.running_game().players.losses[&PlayerSide::Default],
        [0, 1]
    );
}

/// _VerifyEnemy 2A368A0: a map with layers asks on which one the enemy is now.
#[test]
fn a_scheduler_counts_only_who_is_on_its_layer() {
    struct Layers;
    impl GameMode for Layers {
        fn multi_layer(&self) -> bool {
            true
        }
    }
    let mut b = start(one(spawn()), Layers);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    let killed = |b: &mut B, layer| {
        b.unit_mut(id).map_layer = layer;
        b.mark_enemy_killed(MAIN, id, false);
        b.scheduler(MAIN).counts.killed
    };
    assert_eq!(killed(&mut b, PlayerSide::SideA), 0);
    assert_eq!(killed(&mut b, PlayerSide::Default), 1);
}

/// 2A3AEA8 and 2A39768 as they return: a wave and a fragment before what they begin, and an action once it has
/// begun, unless it is not valid. State 3 follows a wait with a limit, 4 one without.
#[test]
fn the_rows_of_a_wave_follow_its_course() {
    let late = Action {
        pre_delay: 1.,
        ..spawn()
    };
    let mut r = one(spawn());
    let wave = &mut r.stage.waves[0];
    wave.fragments[0].actions.push(late);
    wave.max_time_waiting_for_next_wave = 0.1;
    r.stage.waves.push(Wave::default());
    let mut b = B::with_game_mode(Arc::new(crate::engine::DefaultGameMode), 0, 0);
    b.record_trace();
    b.start_game(Arc::new(r));
    let refuse: Listener = Arc::new(|b, (_, arg)| {
        let Arg::Action(a) = arg else { panic!() };
        let valid = b.action_data(&a).pre_delay == 0.;
        b.action_mut(&a).valid = valid;
    });
    b.events.listen(BattleEvent::BeforeAction, false, &refuse);
    advance_until(&mut b, |b| b.scheduler(MAIN).completed_waves == 1);
    let id = b.enemies().next().unwrap().0;
    b.finish_me(id, Reason::HpZero);
    advance_until(&mut b, |b| !b.is_playing());
    let rows = b.trace().unwrap().iter().filter_map(|r| {
        Some(match r.event {
            Event::Wave { completed, state } => format!("wave {completed} {state}"),
            Event::Fragment { completed, index } => format!("fragment {completed} {index}"),
            Event::Action {
                completed,
                index,
                action_type,
            } => format!("action {completed} {index} {action_type}"),
            Event::Create { .. } => "create".into(),
            Event::Spawn { counts } => format!("spawn {}", counts.final_enemies),
            Event::Recycle { .. } => "recycle".into(),
            Event::Ledger { counts } => format!("ledger {}", counts.final_enemies),
            _ => return None,
        })
    });
    assert_eq!(
        rows.collect::<Vec<_>>(),
        [
            "wave 0 0",
            "fragment 0 0",
            "action 0 0 0",
            "create",
            "spawn 1",
            "wave 0 3",
            "wave 1 0",
            "wave 1 4",
            "recycle",
            "ledger 0"
        ]
    );
}

/// CreateEnemy 26DDA00 as it ends, once the enemy has started: the list of its route and the place in it. One that
/// the pool does not have has its row as well (26DDB34).
#[test]
fn the_row_of_a_new_enemy_tells_its_route() {
    struct Empty;
    impl GameMode for Empty {
        fn allocate_enemy(&self, _: &mut B, _: &'static str) -> Option<I> {
            None
        }
    }
    let created = |mode: Arc<dyn GameMode>, extra: bool| {
        let mut r = one(spawn());
        let routes = &mut r.stage.routes;
        if extra {
            routes.extra = vec![None, routes.level[2].take()];
        }
        let mut b = B::with_game_mode(mode, 0, 0);
        b.record_trace();
        b.start_game(Arc::new(r));
        let from = b.trace().unwrap().len();
        let action = b.new_action(Action {
            use_extra_route: extra,
            route_index: if extra { 1 } else { 2 },
            ..spawn()
        });
        let work = b.dispatch_action(MAIN, action, None);
        b.start_battle_coroutine(None, work);
        let rows = b.trace().unwrap()[from..].iter();
        let rows: Vec<_> = rows.map(|r| r.event.clone()).collect();
        let at = rows.iter().position(|e| matches!(e, Event::Create { .. }));
        let at = at.unwrap();
        let started = rows[..at].iter().any(|e| matches!(e, Event::Foot { .. }));
        let Event::Create {
            uid,
            key,
            extra,
            route,
            ..
        } = &rows[at]
        else {
            unreachable!()
        };
        assert_eq!(key, "enemy_1007_slime");
        (*uid != 0, started, *extra, *route)
    };
    assert_eq!(created(Arc::new(DriverMode), false), (true, true, 0, 2));
    assert_eq!(created(Arc::new(DriverMode), true), (true, true, 1, 1));
    assert_eq!(created(Arc::new(Empty), false), (false, false, 0, 2));
}
