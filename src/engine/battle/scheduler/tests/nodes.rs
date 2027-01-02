//! Execute the exact exported nodes, including the two serialized outside the buff table.
use super::*;
use crate::engine::{
    Blackboard,
    BlackboardValue::{Number, String as Text},
    action::{BUFF, FROM_ABILITY, FROM_PROJECTILE},
    battle::{
        ability_component_tests::{basic, install, spec},
        buff_tests::buff,
        projectile_rule_tests::fire_at,
        projectile_tests::{made, shooter, simple},
    },
};
use crate::entity::{
    Aim, BattleSide, Targeting,
    cursor::{At, Slot},
};
use crate::stage::{GridPosition, prefab::shipped};

const SLIME: &str = "enemy_1007_slime";
fn scenario() -> Run {
    let mut a = spawn();
    a.pre_delay = 500.;
    let mut r = one(a);
    r.stage.routes.extra = vec![r.stage.routes.level[2].clone(); 3];
    r.stage.branches.insert(
        "dysuih_body".into(),
        vec![Fragment {
            pre_delay: 0.,
            actions: (0..3)
                .map(|route_index| Action {
                    route_index,
                    ..spawn()
                })
                .collect(),
        }],
    );
    r
}
fn host(b: &mut B) -> I {
    let route = b.stage().routes.level[2].clone().unwrap();
    b.spawn_with_route(MAIN, SLIME, route, &summon::RouteSpawn::default())
        .unwrap()
}
fn shot(b: &mut B, id: I, summon: bool) -> I {
    let parts = if summon {
        vec![crate::parts::projectile::read::crgun_summon()]
    } else {
        vec![]
    };
    let data = Arc::new(made("projectile_enemy_crgun", simple(10.), parts));
    let a = install(b, id, spec(shooter(basic(), data.clone())));
    let board = b.ability(&a).board.clone();
    b.write(Some(&board), "enemy_key", Text(SLIME.into()));
    b.write(Some(&board), "offset_bound", Number(0.125));
    fire_at(b, &a, &data, Aim::Tile(GridPosition { row: 2, col: 3 }))
}

#[test]
fn shipped_scheduler_nodes_and_projectile() {
    let rows = [
        ("AddGameFinishBlockerByKey", "trap_bldore_block_game"),
        ("RemoveGameFinishBlockerByKey", "trap_bldore_block_game"),
        ("FinishGame", "enemy_lrtsia[wingame]"),
        ("WinGame", "enemy_lancfd_act3fun_win[on_finish]"),
        ("MoveNextLevelBranch", "agbmes_t[branch]"),
        ("PickRandomBranchPhase", "cledub_s4[summon_enemy]"),
        ("SkipCurrentBranchWave", "enemy_shadvr_hide_ui"),
        ("ModifyRuntimeRouteUseBranchRoute", "acfnc[insert-cp]"),
        ("SummonEnemiesFollowBranchRoute", "enemy_dysuih_summon_body"),
        ("SurvivalSummonEnemiesFollowBranchRoute", "xb2fke[spawn]"),
        ("SummonEnemiesOnTargetTile", "enemy_dycant_s[summon]"),
        (
            "SummonEnemyOnTargetTileWithRuntimeRoute",
            "tests/schedule/projectile_enemy_eltrsm_s.5622956786222264907.json",
        ),
        (
            "SummonTrackingEnemyWithFixedDirection",
            "data/prefabs/enemy/enemy_5003_fostfd.json",
        ),
        ("FinishCurrentWave", "enemy_amiy[trigger_blink_1]"),
        ("TrackEnemyInLaterWave", "enemy_amiy[trigger_blink_1]"),
        ("ReleaseEnemyFromCurrentWave", "enemy_mhrors_sleep_listener"),
        ("MarkEnemyKilledAndUnharmful", "enemy_nspace[reborn]"),
        ("SwitchSide", "enemy_trspsb_eating"),
        ("SwitchSide", "switch_side_when_start"),
        ("ModifyLifePoint", "enemy_mjcdog_char[mark]"),
        ("ModifyLifePoint", "farm_t_1"),
        ("ActivePredifinedInst", "trap_bonore_active_outset"),
        ("SummonEnemiesFollowMyRoute", "deathrattle_sum[walk_only]"),
        ("SummonEnemiesFollowMyRouteWithBuff", "enemy_cjmag_summon"),
    ];
    let mut base = scenario();
    let lists = shipped::scheduler_nodes(&rows, &mut base);
    assert_eq!(lists.len(), rows.len());
    for ((name, template), list) in rows.into_iter().zip(lists) {
        let mut r = base.clone();
        if name == "ActivePredifinedInst" {
            let at = GridPosition { row: 3, col: 5 };
            r.squad = crate::engine::battle::side_tests::load(
                &[("char_284_spot", at), ("char_503_rang", at)],
                &[],
                BattleSide::Enemy,
            )
            .squad;
            for d in &mut r.squad {
                d.alias = "trap_026_inverter#1".into();
            }
        }
        let mut b = start(r, DriverMode);
        let id = host(&mut b);
        let old = b.cursor(b.move_cursor(id)).route.clone();
        let mut snap = b.snapshot();
        snap.source = Some(id);
        snap.target = Some(id);
        snap.buff = b.add_buff(id, Some(id), buff("caller", &[])).unwrap();
        snap.tile = Some(b.grid(id));
        let mut bb = Blackboard::default();
        for k in ["branch_id", "branch_left", "branch_right"] {
            bb.put(k, Text("dysuih_body".into()));
        }
        bb.put("enemy_key", Text(SLIME.into()));
        bb.put("action_index", Number(2.));
        bb.put("cnt", Number(2.));
        bb.put("alias", Text("trap_026_inverter#1".into()));
        if name == "ModifyLifePoint" {
            bb.put("value", Number(-1.));
        }
        let board = b.boards.insert(bb);
        let sc = b.scheduler_mut(MAIN);
        if name == "RemoveGameFinishBlockerByKey" {
            sc.block_finish(&"trap_bldore_block_game".into(), true);
        }
        b.list_enemy(MAIN, id, true);
        let source = match name {
            "SummonEnemyOnTargetTileWithRuntimeRoute" => {
                snap.projectile = Some(shot(&mut b, id, false));
                FROM_PROJECTILE
            }
            "SummonTrackingEnemyWithFixedDirection" => FROM_ABILITY,
            "ActivePredifinedInst" => {
                let cards: Vec<_> = b.hand(PlayerSide::Default).collect();
                assert_eq!(cards.len(), 2);
                for c in cards {
                    b.card_mut(c).reasons.insert("deck_default_hidden".into());
                }
                BUFF
            }
            _ => BUFF,
        };
        let apply = |b: &mut B| b.run_actions(&list, Some(&board), source, &mut snap.clone());
        if name == "ReleaseEnemyFromCurrentWave" {
            use crate::engine::battle::reborn_tests::grant;
            grant(&mut b, id, false);
            let mut fall = b.clone();
            let tile = fall.enemy(id).registered.unwrap();
            assert!(fall.fall_down(id, tile, fall.enemy(id).motion()));
            assert!(!fall.is_reborning(id));
            assert_eq!(fall.unit(id).finish_reason, Some(Reason::Falldown));
            assert_eq!(fall.scheduler(MAIN).counts.finished, 1);
            b.suicide(id, false, false);
            assert!(b.is_reborning(id));
            assert_eq!(b.scheduler(MAIN).wave_enemies, [id]);
        }
        let result = apply(&mut b);
        assert_eq!(result, name != "WinGame", "{name} {template}");
        let sc = b.scheduler(MAIN);
        match name {
            "AddGameFinishBlockerByKey" => assert_eq!(sc.blockers["trap_bldore_block_game"], 1),
            "RemoveGameFinishBlockerByKey" => assert!(sc.blockers.is_empty()),
            "FinishGame" => assert_eq!(b.game().unwrap().result(), Some(GameResult::Win)),
            "WinGame" => assert_eq!(b.game().unwrap().result(), None),
            "MoveNextLevelBranch" | "PickRandomBranchPhase" => assert_eq!(sc.serial, 2, "{name}"),
            "SkipCurrentBranchWave" => assert!(sc.skip_branch),
            "ModifyRuntimeRouteUseBranchRoute" => {
                assert_ne!(b.cursor(b.move_cursor(id)).route, old)
            }
            "SummonEnemiesFollowBranchRoute" => {
                assert_eq!((sc.serial, sc.final_enemies.len()), (4, 4));
                b.write(Some(&board), "action_index", Number(3.));
                assert!(!apply(&mut b));
                assert_eq!(b.scheduler(MAIN).serial, 7);
            }
            "SurvivalSummonEnemiesFollowBranchRoute" => {
                assert_eq!((sc.serial, sc.final_enemies.len()), (2, 4))
            }
            "SummonEnemiesOnTargetTile" => {
                b.finish_game(GameResult::Win, false, None);
                tick(&mut b);
                assert_eq!(b.scheduler(MAIN).serial, 1);
            }
            "SummonEnemyOnTargetTileWithRuntimeRoute" => {
                let [x, y, _] = b.shot(snap.projectile.unwrap()).position;
                for _ in 0..10 {
                    tick(&mut b);
                }
                assert_eq!(b.scheduler(MAIN).serial, 2);
                let r = &b.stage().routes.runtime[&2];
                assert_eq!(
                    b.stage().routes.get(r).data.start,
                    GridPosition::from_vector_position(x, y)
                );
            }
            // The wrong class stops the loop after the first birth (2A34164).
            "SummonTrackingEnemyWithFixedDirection" => assert_eq!(sc.serial, 2),
            "FinishCurrentWave" | "ReleaseEnemyFromCurrentWave" => {
                assert!(sc.wave_enemies.is_empty() && sc.final_enemies == [id]);
                assert_eq!((sc.counts.finished, sc.counts.killed), (0, 0));
                if name == "ReleaseEnemyFromCurrentWave" {
                    b.tick_reborn(id, Fp::from(2));
                    assert!(b.alive(id));
                    b.suicide(id, false, false);
                    let sc = b.scheduler(MAIN);
                    assert_eq!(sc.final_enemies, [id]);
                    assert_eq!((sc.counts.finished, sc.counts.killed), (1, 1));
                    b.recycle_unit(id);
                    let sc = b.scheduler(MAIN);
                    assert!(sc.final_enemies.is_empty());
                    assert_eq!((sc.counts.finished, sc.counts.killed), (1, 1));
                }
            }
            "TrackEnemyInLaterWave" => {
                let sc = b.scheduler_mut(MAIN);
                sc.finish_current_wave(false);
                sc.completed_waves = 2;
                b.merge_reservations(MAIN);
                assert_eq!(b.scheduler(MAIN).wave_enemies, [id]);
            }
            "MarkEnemyKilledAndUnharmful" => assert!(
                b.enemy(id).unharmful && sc.counts.killed == 1 && sc.final_enemies.is_empty()
            ),
            "SwitchSide" => {
                let mark = template == "enemy_trspsb_eating";
                assert_eq!(b.unit(id).side, BattleSide::Ally);
                assert_eq!(
                    (b.enemy(id).unharmful, sc.counts.killed),
                    (mark, i32::from(mark))
                );
                assert_eq!(sc.final_enemies, [id]);
            }
            "ModifyLifePoint" => assert_eq!(
                b.game().unwrap().players.losses[&PlayerSide::Default],
                if template == "farm_t_1" {
                    [1, 0]
                } else {
                    [0, 1]
                }
            ),
            "ActivePredifinedInst" => {
                let first = b.find_card(PlayerSide::Default, 1).unwrap();
                let second = b.find_card(PlayerSide::Default, 2).unwrap();
                assert!(b.card(first).reasons.is_empty() && !b.card(second).reasons.is_empty());
                assert!(!apply(&mut b));
                b.card_mut(first).reasons.insert("other".into());
                assert!(apply(&mut b));
                assert!(b.card(first).reasons.contains("other"));
            }
            "SummonEnemiesFollowMyRoute" | "SummonEnemiesFollowMyRouteWithBuff" => {
                assert_eq!(sc.serial, 1);
                tick(&mut b);
                assert_eq!(b.scheduler(MAIN).serial, 3, "{name}");
                assert_eq!(
                    b.scheduler(MAIN).final_enemies.len(),
                    if name.ends_with("WithBuff") { 1 } else { 3 }
                );
                let mut children = 0;
                for (who, e) in b.enemies().filter(|(who, _)| *who != id) {
                    children += 1;
                    assert_eq!(e.host_uid, b.instance_uid(id));
                    assert_eq!(
                        b.enabled_buffs(
                            who,
                            "enemy_cjbfod_trace_target",
                            crate::engine::By::Anyone
                        )
                        .count(),
                        usize::from(name.ends_with("WithBuff"))
                    );
                }
                assert_eq!(children, 2);
            }
            _ => unreachable!(),
        }
    }
    let mut r = scenario();
    let i = r.stage.enemies.position(SLIME).unwrap();
    r.enemies[i].class = DATA
        .1
        .enemy(&Log::default(), "enemy_10102_crblt")
        .unwrap()
        .class
        .clone();
    let mut b = start(r, DriverMode);
    let id = host(&mut b);
    let projectile = shot(&mut b, id, true);
    assert_eq!(b.scheduler(MAIN).serial, 2);
    assert_eq!(b.enemies().count(), 2);
    let (other, e) = b.enemies().find(|(who, _)| *who != id).unwrap();
    assert_eq!(e.host_uid, b.instance_uid(id));
    assert_eq!(
        b.unit(other)
            .own
            .find::<crate::parts::unit::followers::Host>()
            .unwrap()
            .0
            .lock(&b),
        Some(projectile)
    );
    // ChangePathMotionMode can replace the cursor after Init; the birth route retains the map draw.
    let data = &b.stage().routes.get(&b.stage().routes.runtime[&2]).data;
    assert_eq!(data.end, GridPosition { row: 2, col: 3 });
    assert_ne!(data.spawn_offset, (0., 0.));
    assert!(
        b.scheduler(MAIN).wave_enemies.is_empty() && b.scheduler(MAIN).final_enemies.is_empty()
    );
}

#[test]
fn faust_only_observes_the_branch_cursor() {
    let mut b = start(scenario(), DriverMode);
    let id = host(&mut b);
    let trigger =
        crate::engine::battle::search_tests::triggers(&mut b, id, shipped::faust_branch_trigger);
    let mut board = Blackboard::default();
    board.put("branch_id", Text("dysuih_body".into()));
    b.reset_trigger(
        &trigger,
        &Targeting {
            board: board.into(),
            ability: None,
            purpose: 0,
            range: crate::engine::RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    assert!(b.search_trigger(&trigger, false) && b.trigger_contains(&trigger, (0., 0.)));
    assert_eq!(b.trigger_target(&trigger), None);
    assert!(b.branch_route(MAIN, "dysuih_body", 0).is_some());
    assert!(!b.search_trigger(&trigger, false));
}

#[test]
fn shipped_fragment_waits_release_on_the_first_due_tick() {
    for (stage, waits) in [("main_00-03", [15, 25]), ("main_00-11", [30, 30])] {
        let r = Run::load(&DATA.0, stage, &DATA.1, &Default::default()).unwrap();
        let mut b = start(r, crate::engine::DefaultGameMode);
        b.set_life_point(PlayerSide::Default, 100, false);
        let mut released = Vec::new();
        for _ in 0..12000 {
            let before = b.user_fixed_play_time().0;
            let waiting: Vec<_> = b
                .enemies()
                .filter_map(|(id, _)| {
                    let at = At {
                        id,
                        slot: Slot::Main,
                    };
                    let c = b.cursor(at);
                    let cp = &c.points.get(c.index)?.data;
                    (cp.kind == 3).then_some((at, c.index, cp.time, c.snapshot.fragment_start))
                })
                .collect();
            tick(&mut b);
            for (at, index, seconds, epoch) in waiting {
                let due = epoch + Fp::from_float(seconds);
                assert!(before < due, "{stage}: missed deadline");
                assert_eq!(
                    b.cursor(at).index > index,
                    b.user_fixed_play_time().0 >= due,
                    "{stage} {}",
                    b.fixed_frame_cnt()
                );
                if b.cursor(at).index > index {
                    released.push(seconds as i32);
                }
            }
            if released.len() == 2 {
                break;
            }
        }
        assert_eq!(released, waits, "{stage}");
    }
}

#[test]
fn main_00_06_skipped_story_completes_inside_dispatch() {
    let r = Run::load(&DATA.0, "main_00-06", &DATA.1, &Default::default()).unwrap();
    let mut b = start(r, crate::engine::DefaultGameMode);
    let seen = Arc::new(Mutex::new(None));
    let save = seen.clone();
    let before: Listener = Arc::new(move |b, (_, arg)| {
        let Arg::Action(a) = arg else { panic!() };
        if b.action_data(&a).action_type == 2 {
            *save.lock().unwrap() = Some((b.fixed_frame_cnt(), b.scheduler(MAIN).blocking));
        }
    });
    b.events.listen(BattleEvent::BeforeAction, false, &before);
    tick(&mut b);
    assert_eq!(*seen.lock().unwrap(), Some((1, 1)));
    assert_eq!(b.scheduler(MAIN).blocking, 0);
}
