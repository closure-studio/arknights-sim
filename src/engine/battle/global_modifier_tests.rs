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
