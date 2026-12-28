//! The modifiers that belong to no unit: _ApplyGlobalModifier 26CEF0C and _DoApplyGlobalModifier 26ED144.
use super::modifier_tests::{Log, does};
use super::node_tests::{Act, act, run};
use super::side_tests::advance_until;
use super::skill_tests::{alone, only, run_to};
use super::talent_tests::neighbours;
use super::*;
use crate::engine::{Arg, CancelReason, Listener, Modifier, ObjectPtr, TargetType, UnitEvent};
use serde_json::{Value, json};

/// What a test does as the mode or one of the units hears of a modifier, by the name of the step.
type Edit = fn(&str, &mut BattleController, &mut Modifier, [InstanceId; 2]);

struct Mode {
    log: Log,
    edit: Edit,
    ids: [InstanceId; 2],
    /// Whether the battle ends as no life point is left.
    ends: bool,
}

impl GameMode for Mode {
    fn on_applying_global_modifier(&self, battle: &mut BattleController, modifier: &mut Modifier) {
        self.log.say("mode".into());
        (self.edit)("mode", battle, modifier, self.ids);
    }
    fn on_player_life_to_zero(&self, battle: &mut BattleController, side: PlayerSide) {
        self.log.say("zero".into());
        if self.ends {
            DefaultGameMode.on_player_life_to_zero(battle, side);
        }
    }
}

/// Croissant as A and Rangers as B. The log has the number of each buff event with its unit, `e` before one of
/// the pool of the unit, and `g7` or `life` with the change for those of the battle.
fn told(edit: Edit, ends: bool) -> (BattleController, [InstanceId; 2], Log) {
    let (mut b, first, second) = neighbours();
    let (ids, log) = ([first, second], Log::default());
    for (who, id) in ["A", "B"].into_iter().zip(ids) {
        for event in [
            BuffEvent::BeforeApplyingModifier,
            BuffEvent::ApplyingModifier,
            BuffEvent::OutputModifier,
            BuffEvent::BeforeTargetApplyModifier,
            BuffEvent::AppliedModifier,
        ] {
            let (log, name) = (log.clone(), format!("{who}{}", event as u32));
            does(&mut b, id, event, move |b, snapshot| {
                log.say(name.clone());
                edit(&name, b, &mut snapshot.modifier, ids);
            });
        }
        for (event, name) in [
            (UnitEvent::OutputModifier, "8"),
            (UnitEvent::AppliedModifier, "7"),
        ] {
            let (log, name) = (log.clone(), format!("e{who}{name}"));
            let hears: Listener = Arc::new(move |_, (unit, _)| {
                assert_eq!(unit, Some(id));
                log.say(name.clone());
            });
            b.unit_mut(id).events.listen(event, false, &hears);
        }
    }
    let applied = log.clone();
    let applied: Listener = Arc::new(move |_, _| applied.say("g7".into()));
    b.events
        .listen(BattleEvent::AppliedModifier, false, &applied);
    let changed = log.clone();
    let changed: Listener = Arc::new(move |_, (_, given)| {
        let Arg::LifeDelta(delta) = given else {
            panic!("a life delta");
        };
        changed.say(format!("life{}", delta.as_int()));
    });
    b.events
        .listen(BattleEvent::LifePointChanged, false, &changed);
    b.mode = Arc::new(Mode {
        log: log.clone(),
        edit,
        ids,
        ends,
    });
    (b, ids, log)
}

/// G1: the mode hears first, then the source, even of a change of zero or one that is cancelled, and no event of a
/// target comes. Whoever is the source after the write hears of that. It is rounded to the even number. There
/// was no T 7, and the source could change nothing.
#[test]
fn a_change_of_the_cost_goes_by_the_mode_and_its_source() {
    let all = "mode A8 eA8 A7 eA7 g7";
    let cases: [(&str, bool, i32, Edit, &str, i32, bool); 13] = [
        ("one", true, 1, |_, _, _, _| {}, all, 1, true),
        ("nobody", false, 1, |_, _, _, _| {}, "mode g7", 1, true),
        ("less", true, -3, |_, _, _, _| {}, all, -3, true),
        ("zero", true, 0, |_, _, _, _| {}, "mode A8 eA8", 0, true),
        (
            "cancelled by the mode",
            true,
            1,
            |at, _, m, _| {
                if at == "mode" {
                    m.cancel(CancelReason::Interrupt);
                }
            },
            "mode A8 eA8",
            0,
            true,
        ),
        (
            "cancelled by the source",
            true,
            1,
            |at, _, m, _| {
                if at == "A8" {
                    m.cancel(CancelReason::None);
                }
            },
            "mode A8 eA8",
            0,
            true,
        ),
        (
            "2.5",
            true,
            1,
            |at, _, m, _| {
                if at == "A8" {
                    m.set_value(Fp::from_float(2.5));
                }
            },
            all,
            2,
            true,
        ),
        (
            "3.5",
            true,
            1,
            |at, _, m, _| {
                if at == "mode" {
                    m.set_value(Fp::from_float(3.5));
                }
            },
            all,
            4,
            true,
        ),
        // It has no such branch.
        (
            "without events",
            true,
            1,
            |at, _, m, _| {
                if at == "mode" {
                    m.flags = Modifier::SKIP_MODIFIER_EVENT;
                }
            },
            all,
            1,
            true,
        ),
        (
            "of another one",
            true,
            1,
            |at, b, m, [_, other]| {
                if at == "A8" {
                    m.source = Some(ObjectPtr::new(b, other));
                }
            },
            "mode A8 eA8 B7 eB7 g7",
            1,
            true,
        ),
        (
            "of nobody any more",
            true,
            1,
            |at, _, m, _| {
                if at == "A8" {
                    m.source = None;
                }
            },
            "mode A8 eA8 g7",
            1,
            true,
        ),
        (
            "at the end of the battle",
            true,
            1,
            |at, b, _, _| {
                if at == "mode" {
                    b.finish_game(GameResult::Lose, false, None);
                }
            },
            "mode",
            0,
            false,
        ),
        // Only the writer asks again (2732AE0).
        (
            "as the source ends the battle",
            true,
            1,
            |at, b, _, _| {
                if at == "A8" {
                    b.finish_game(GameResult::Lose, false, None);
                }
            },
            all,
            0,
            false,
        ),
    ];
    for (case, sourced, change, edit, expected, by, playing) in cases {
        let (mut b, [first, _], log) = told(edit, true);
        b.set_side_cost(PlayerSide::Default, 10);
        let from = b.trace().unwrap().len();
        b.modify_cost(sourced.then_some(first), change);
        assert_eq!(log.take(), expected, "{case}");
        assert_eq!(b.game().unwrap().cost(), 10 + by, "{case}");
        let rows = b.trace().unwrap()[from..].iter();
        let rows: Vec<_> = rows
            .filter_map(|row| match row.event {
                Event::Log {
                    log_type: 9, after, ..
                } => Some(("cost", f32::from_bits(after) as i32)),
                Event::CostMod { delta, .. } => Some(("change", delta)),
                _ => None,
            })
            .collect();
        // The request comes first. What the battle hears of has its row even if it changed nothing.
        let mut wanted = vec![("change", change)];
        if expected.contains("g7") {
            wanted.push(("cost", 10 + by));
        }
        assert_eq!(rows, wanted, "{case}");
        if !playing {
            b.modify_cost(Some(first), change);
            assert_eq!(log.take(), "", "{case}");
        }
    }
}

/// 26ED810: what it has changed is known after the write, and one that finds no room has still been applied.
#[test]
fn a_source_hears_what_its_change_has_come_to() {
    for (from, change, came) in [(10, 5, 5), (97, 5, 2), (99, 5, 0), (3, -5, -3)] {
        let (mut b, first, _) = neighbours();
        b.set_side_cost(PlayerSide::Default, from);
        let log = Log::default();
        let hears = log.clone();
        does(
            &mut b,
            first,
            BuffEvent::AppliedModifier,
            move |b, snapshot| {
                let own = &snapshot.modifier;
                assert_eq!(own.target_type(), TargetType::Cost);
                assert_eq!(own.target.map(|target| target.lock(b)), None);
                hears.say(own.real_delta.as_int().to_string());
            },
        );
        b.modify_cost(Some(first), change);
        assert_eq!(log.take(), came.to_string());
        assert_eq!(b.game().unwrap().cost(), from + came);
    }
}

/// `_blackboardKey` or its like, with `value` on the board.
fn node(class: &str, fields: Value, key: &str, value: f32) -> Act {
    act(class, fields).with(key, value)
}

fn limit(value: f32, minus: bool) -> Act {
    let fields = json!({
        "_sourceType": "BUFF_OWNER",
        "_blackboardKey": "value_char",
        "_isMins": minus,
        "_getPlayerSideSource": false,
    });
    node("ModifyCharacterLimit", fields, "value_char", value)
}

fn max_cost(value: f32, minus: bool, ensures: bool) -> Act {
    let fields = json!({
        "_sourceType": "SOURCE",
        "_isMinus": minus,
        "_ensureCurCostNotExceedMax": ensures,
    });
    node("ModifyMaxCost", fields, "max_cost", value)
}

fn life(value: f32, minus: bool) -> Act {
    let fields = json!({
        "_sourceType": "BUFF_OWNER",
        "_isSub": minus,
        "_blackboardKey": "value",
        "_isReachExit": false,
    });
    node("ModifyLifePoint", fields, "value", value)
}

fn add_temporary(value: f32) -> Act {
    let fields = json!({ "_sourceType": "BUFF_OWNER" });
    node("AddTempLifePoint", fields, "life_point", value)
}

/// G2, 26CC1F8: the limit stays from 0 to 99, and the next operator asks for it.
#[test]
fn a_node_changes_how_many_operators_there_can_be() {
    let (mut b, id, _) = neighbours();
    for (value, minus, left) in [
        (200., false, 99),
        (3., true, 96),
        (200., true, 0),
        (2.9, false, 2),
    ] {
        assert!(run(&mut b, id, 0, &[limit(value, minus)]));
        assert_eq!(b.game().unwrap().player(PlayerSide::Default).limit, left);
    }
    // Without a key it does nothing, and says so (31D5E48).
    let none = limit(1., false).but("_blackboardKey", json!(""));
    assert!(!run(&mut b, id, 0, &[none]));
    assert_eq!(b.game().unwrap().player(PlayerSide::Default).limit, 2);

    let second = |limit| {
        let squad = [
            ("char_201_moeshd", 330, (3, 5), 3),
            ("char_503_rang", 690, (4, 5), 2),
        ];
        let (data, prefabs) = &*super::side_tests::DATA;
        let input = super::ability_tests::input(&squad);
        let run = Run::load(data, "main_01-01", prefabs, &input).unwrap();
        let mut b = super::side_tests::start(run);
        run_to(&mut b, 600);
        assert_eq!(b.operators().count(), 1);
        b.modify_character_limit(
            None,
            limit - b.game().unwrap().player(PlayerSide::Default).limit,
            false,
        );
        run_to(&mut b, 700);
        b.operators().count()
    };
    assert_eq!([second(1), second(2)], [1, 2]);
}

/// G2, 2732F20-48 and 26D4F74-A0: the maximum is at most that of the level, and only a node that takes something
/// from it can ask for the cost to follow, once whoever hears of it has done so.
#[test]
fn a_node_changes_the_most_that_the_cost_can_be() {
    for (minus, ensures, cost) in [(true, true, 89), (true, false, 95), (false, true, 95)] {
        let (mut b, id, _) = neighbours();
        let cap = b.game().unwrap().run.cap;
        assert_eq!(cap, 99);
        b.set_side_cost(PlayerSide::Default, 95);
        let log = Log::default();
        let hears = log.clone();
        does(&mut b, id, BuffEvent::AppliedModifier, move |b, _| {
            let player = b.game().unwrap().player(PlayerSide::Default);
            hears.say(format!("{}/{}", player.cost, player.max_cost));
        });
        assert!(run(&mut b, id, 0, &[max_cost(10., minus, ensures)]));
        let max = if minus { 89 } else { 99 };
        assert_eq!(log.take(), format!("95/{max}"));
        let p = b.game().unwrap().player(PlayerSide::Default);
        assert_eq!((p.cost, p.max_cost), (cost, max));
        assert!(run(&mut b, id, 0, &[max_cost(500., false, false)]));
        assert_eq!(b.game().unwrap().player(PlayerSide::Default).max_cost, 99);
    }
}

/// 2732C00-2C, 27343A8: no point comes at the maximum of the moment, and the first one after it takes a period.
#[test]
fn the_cost_comes_up_to_the_maximum_of_the_moment() {
    let mut b = alone("char_284_spot", &[], |_| {});
    run_to(&mut b, 40);
    let id = only(&b);
    b.set_side_cost(PlayerSide::Default, 50);
    b.modify_max_cost(None, 52 - 99, false);
    run_to(&mut b, 200);
    assert_eq!(b.game().unwrap().cost(), 52);
    b.modify_cost(Some(id), -1);
    let start = b.fixed_frame_cnt();
    advance_until(&mut b, |b| b.game().unwrap().cost() == 52);
    let period = b.game().unwrap().run.period / crate::engine::FIXED_DELTA_TIME_FP;
    let waited = (b.fixed_frame_cnt() - start) as i32;
    assert!((waited - period.round().as_int()).abs() <= 1, "{waited}");
}

/// G4, 26ED41C-9B8 and 26D5500-70: temporary points take a loss first, the others have no maximum, and those that
/// listen to the life points hear last, of what was to change. The temporary ones were not there.
#[test]
fn a_loss_of_life_points_takes_the_temporary_ones_first() {
    let all = "mode A8 eA8 A7 eA7 g7";
    let nothing: Edit = |_, _, _, _| {};
    for (act, normal, temporary, came, log) in [
        (life(3., true), 4, 0, -1, "life-3"),
        (life(1., true), 5, 1, 0, "life-1"),
        (life(-2., false), 5, 0, 0, "life-2"),
        (life(4., false), 9, 2, 4, "life4"),
        (life(200., false), 205, 2, 200, "life200"),
        (add_temporary(2.), 5, 4, 0, ""),
    ] {
        let (mut b, [id, _], told) = told(nothing, true);
        let player = b.running_game().player_mut(PlayerSide::Default);
        (player.life_point, player.temp_life_point) = (5, 2);
        let real = Log::default();
        let hears = real.clone();
        does(
            &mut b,
            id,
            BuffEvent::AppliedModifier,
            move |_, snapshot| {
                hears.say(snapshot.modifier.real_delta.as_int().to_string());
            },
        );
        assert!(run(&mut b, id, 0, std::slice::from_ref(&act)), "{act:?}");
        let expected = format!("{all} {log}");
        assert_eq!(told.take(), expected.trim_end(), "{act:?}");
        let player = b.game().unwrap().player(PlayerSide::Default);
        let left = (player.life_point, player.temp_life_point);
        assert_eq!(left, (normal, temporary), "{act:?}");
        assert_eq!(real.take(), came.to_string(), "{act:?}");
    }
    // One of nothing is cancelled, and of temporary ones not even made (26D5710).
    let (mut b, [id, _], told) = told(nothing, true);
    assert!(!run(&mut b, id, 0, &[life(0., false)]));
    assert_eq!(told.take(), "mode A8 eA8");
    for value in [0., -1.] {
        assert!(!run(&mut b, id, 0, &[add_temporary(value)]));
        assert_eq!(told.take(), "");
    }
}

/// 26ED968 and its like: the sums of whole numbers wrap, so too many life points are none. The highest number
/// stayed before.
#[test]
fn too_many_life_points_are_lost() {
    let (mut b, ..) = told(|_, _, _, _| {}, true);
    b.running_game().player_mut(PlayerSide::Default).life_point = 1;
    for left in [(1 << 30) + 1, 0] {
        assert!(b.modify_life_point(None, 1 << 30, PlayerSide::Default, false));
        assert_eq!(b.game().unwrap().life_point(), left);
    }
    assert_eq!(b.game().unwrap().result(), Some(GameResult::Lose));
}

/// 26CDD04-DAC, 2D92FF8: the mode hears at once that nothing is left, before anyone hears of the change, and the
/// rest still comes. If it does not end the battle, it hears so again.
#[test]
fn the_mode_decides_what_the_last_life_point_means() {
    for ends in [true, false] {
        let (mut b, [id, _], log) = told(|_, _, _, _| {}, ends);
        let life = b.game().unwrap().life_point();
        assert!(b.modify_life_point(Some(id), -life - 5, PlayerSide::Default, false));
        let all = format!("mode A8 eA8 zero A7 eA7 g7 life{}", -life - 5);
        assert_eq!(log.take(), all);
        let game = b.game().unwrap();
        assert_eq!(game.life_point(), 0);
        assert_eq!(game.result(), ends.then_some(GameResult::Lose));
        assert_eq!(
            b.modify_life_point(Some(id), -1, PlayerSide::Default, false),
            !ends
        );
        let again = "mode A8 eA8 zero A7 eA7 g7 life-1";
        assert_eq!(log.take(), if ends { "" } else { again });
    }
}

/// 2D930A4: an enemy at the exit is the source of the loss, which its pool still hears of.
#[test]
fn an_enemy_that_leaves_through_the_exit_takes_life_points() {
    let (mut b, _, log) = told(|_, _, _, _| {}, true);
    let enemy = b.enemies().next().unwrap().0;
    for event in [UnitEvent::OutputModifier, UnitEvent::AppliedModifier] {
        let log = log.clone();
        let hears: Listener = Arc::new(move |_, (_, given)| {
            let Arg::Modifier(own) = given else {
                panic!("a modifier");
            };
            assert_eq!(own.target_type(), TargetType::LifePoint);
            log.say(format!("E{}", own.real_delta.as_int()));
        });
        b.unit_mut(enemy).events.listen(event, false, &hears);
    }
    let life = b.game().unwrap().life_point();
    b.finish_me(enemy, Reason::ReachExit);
    assert_eq!(log.take(), "mode E0 E-1 g7 life-1");
    assert_eq!(b.game().unwrap().life_point(), life - 1);
}

fn logs(b: &BattleController, from: usize) -> Vec<(u8, u8, String, u32, f32, f32)> {
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| match &r.event {
        Event::Log {
            log_type,
            source,
            delta,
            after,
            ..
        } => Some((
            *log_type,
            source.kind,
            source.key.clone(),
            source.uid,
            f32::from_bits(*delta),
            f32::from_bits(*after),
        )),
        _ => None,
    });
    rows.collect()
}

/// _OnAppliedModifier 27DAFA0 and _AnalyzeComplexSource 27DB8B8: the source of a change is the unit, or else the
/// tile or the buff whose node it is. That of the cost has none, and a change of nothing no row.
#[test]
fn the_official_row_of_a_change_names_its_source() {
    let (mut b, [unit, _], _) = told(|_, _, _, _| {}, true);
    let side = PlayerSide::Default;
    let player = b.running_game().player_mut(side);
    (player.cost, player.life_point, player.limit) = (10, 6, 8);
    let uid = b.instance_uid(unit);
    let tile = crate::stage::GridPosition { row: 3, col: 5 };
    let ground = b.stage().map.tile(tile).key.to_string();
    let own = super::buff_tests::buff("own", &[]);
    let own = b.add_buff(unit, None, own).unwrap();
    let from = b.trace().unwrap().len();
    b.modify_cost(Some(unit), -3);
    b.modify_cost(None, 0);
    let lose = |b: &mut BattleController, source| {
        assert!(b.modify_life_point(source, -1, side, false));
    };
    lose(&mut b, Some(unit));
    b.within(
        |top| (top.tile, top.buff) = (Some(tile), own),
        |b| lose(b, None),
    );
    b.within(|top| top.buff = own, |b| lose(b, None));
    lose(&mut b, None);
    assert!(b.modify_character_limit(Some(unit), 1, false));
    let croissant = || "char_201_moeshd".to_owned();
    let expected = [
        (9, 0, "-".into(), 0, -3., 7.),
        (10, 1, croissant(), uid, -1., 5.),
        (10, 3, ground, 305, -1., 4.),
        (10, 4, "own".into(), 0, -1., 3.),
        (10, 0, "-".into(), 0, -1., 2.),
        (13, 1, croissant(), uid, 1., 9.),
    ];
    assert_eq!(logs(&b, from), expected);
}

/// The two sides of a battle have types of their own.
#[test]
fn the_official_row_of_a_change_tells_its_side() {
    use PlayerSide::{SideA, SideB};
    let spot = [(super::ability_tests::SPOT, 160, (2, 2), 1)];
    let mut run = super::ability_tests::load("main_00-01", &spot);
    run.current = SideA;
    run.squad[0].side = SideB;
    run.operations.clear();
    let mut b = super::side_tests::start(run);
    let from = b.trace().unwrap().len();
    for side in [SideA, SideB] {
        assert!(b.modify_cost_on(side, None, -1, 0));
        assert!(b.modify_life_point(None, -1, side, false));
    }
    // Every side has this one.
    assert!(b.modify_character_limit(None, 1, false));
    let types: Vec<_> = logs(&b, from).iter().map(|row| row.0).collect();
    assert_eq!(types, [17, 11, 18, 12, 20, 21]);
}

/// SetMaxCost 2732DE8 and SetTempLifePoint 26CDFF4.
#[test]
fn what_stays_as_it_was_has_no_row() {
    let (mut b, ..) = told(|_, _, _, _| {}, true);
    let side = PlayerSide::Default;
    let max = b.game().unwrap().player(side).max_cost;
    let from = b.trace().unwrap().len();
    for max in [max, max - 1, max - 1] {
        b.set_max_cost(side, max);
    }
    for points in [0, 2, 2] {
        b.set_temp_life_point(side, points);
    }
    let rows: Vec<_> = b.trace().unwrap()[from..]
        .iter()
        .map(|r| &r.event)
        .collect();
    let (max, temporary) = (
        Event::CostMax {
            side: 0,
            value: max - 1,
        },
        Event::LifeTemp { side: 0, value: 2 },
    );
    assert_eq!(rows, [&max, &temporary]);
}

/// OnGameOver 27DD52C comes before the state, _OnGiveUpGame 27DCFC8 after it and without a result.
#[test]
fn the_end_of_a_battle_has_its_official_row() {
    for (result, expected) in [
        (Some(GameResult::Win), ["log 1", "state"]),
        (Some(GameResult::Lose), ["log 2", "state"]),
        (None, ["state", "log 0"]),
    ] {
        let (mut b, ..) = neighbours();
        let from = b.trace().unwrap().len();
        match result {
            Some(result) => b.finish_game(result, false, None),
            None => b.give_up_game(),
        }
        let rows = b.trace().unwrap()[from..].iter();
        let rows = rows.filter_map(|r| match &r.event {
            Event::Log {
                log_type: 1, extra, ..
            } => Some(format!("log {extra}")),
            Event::State { to: 3, .. } => Some("state".into()),
            _ => None,
        });
        assert_eq!(rows.collect::<Vec<_>>(), expected);
    }
}
