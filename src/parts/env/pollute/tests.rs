use super::super::tests::{frames, managers, neighbours, node, run};
use super::*;
use crate::engine::{BlackboardValue as V, Reason};
use serde_json::json;
use std::sync::Mutex;

const HERE: Grid = Grid { row: 3, col: 5 };
const START: Grid = Grid { row: 3, col: 0 };
const END: Grid = Grid { row: 3, col: 8 };
const BELOW: Grid = Grid { row: 0, col: 5 };
const WALL: Grid = Grid { row: 4, col: 5 };

pub(in crate::parts) fn polluted(edit: impl FnOnce(&mut crate::stage::Run)) -> (B, Id, Id) {
    let board = [("init_pollut_value", V::String("3,0:40|4,5:90".into()))];
    neighbours(managers(POLLUTED, &board).unwrap(), edit)
}
/// The values that `at` takes one after another.
fn values(b: &mut B, at: Grid, count: u32) -> Vec<i32> {
    let mut seen = vec![b.water_value(at, false).unwrap()];
    for _ in 0..count {
        frames(b, 1);
        seen.push(b.water_value(at, false).unwrap());
    }
    seen.dedup();
    seen
}

/// The road is one area, and it starts from its most polluted tile. The wall is none, whatever its entry says.
#[test]
fn water_follows_its_area_and_gives_it_what_it_gets() {
    let (mut b, _, _) = polluted(|_| {});
    for at in [START, END, BELOW, HERE] {
        assert_eq!(
            [false, true].map(|area| b.water_value(at, area)),
            [Some(40); 2]
        );
    }
    assert!(!b.is_water(WALL));
    assert_eq!(b.water_value(WALL, true), None);
    // Six frames are less than 0.2 s, so that it gives one every 7th frame. The tiles follow every 5th time.
    let copy = b.clone();
    b.pollute_slowly(START, 2);
    b.pollute_slowly(WALL, 50);
    let mut giving = b.clone();
    for area in [41, 42, 42] {
        frames(&mut giving, 7);
        assert_eq!(giving.water_value(END, true), Some(area));
    }
    assert_eq!(values(&mut b, END, 90), [40, 41, 42]);
    assert_eq!(b.water_value(END, true), Some(42));
    // A short fall passes the target and climbs back, a long one ends on it.
    b.pollute_area(HERE, -3);
    assert_eq!(b.water_value(END, true), Some(39));
    assert_eq!(
        values(&mut b, END, 300),
        [42, 32, 33, 34, 35, 36, 37, 38, 39]
    );
    b.pollute_area(HERE, -300);
    assert_eq!(values(&mut b, END, 300), [39, 0]);
    assert_eq!(copy.water_value(END, true), Some(40));
}

/// 294883C
#[test]
fn a_tile_goes_faster_the_further_it_has_to_rise() {
    for (value, target, then) in [
        (0, 100, 4),
        (25, 100, 28),
        (24, 100, 28),
        (49, 100, 52),
        (50, 100, 52),
        (75, 100, 76),
        (-5, 0, 0),
        (5, 0, -5),
        (52, 50, 42),
        (100, 50, 50),
    ] {
        assert_eq!(next(value, target), then, "{value} {target}");
    }
}

/// trap_dhtl_s makes its tile a RIDGE_FIELD (64) and has the areas built anew. 2947A14 undoes both as the trap goes.
#[test]
fn a_dam_parts_the_water_until_it_goes() {
    for dam in [true, false] {
        let (mut b, id, _) = polluted(|run| {
            if dam {
                run.squad[0].tags.push("trap_dhtl".into());
            }
        });
        let build = node("trap_dhtl_s", "RewriteTileOptions", &[]).unwrap();
        let rebuild = node("trap_dhtl_s", "Act31SideTriggerRebuildAreas", &[]).unwrap();
        b.pollute_slowly(HERE, 7);
        assert!(run(&mut b, id, &build, &[]).0);
        assert!(!b.is_water(HERE));
        b.pollute_area(START, 10);
        assert_eq!(
            b.water_value(END, true),
            Some(50),
            "nobody has told the manager yet"
        );
        assert!(run(&mut b, id, &rebuild, &[]).0);
        let ridge = b.pollution().unwrap().tiles.get(&HERE).unwrap();
        assert_eq!((ridge.value, ridge.extra), (-1, 0));
        // Each part starts from what its tiles have by now.
        b.pollute_area(START, 20);
        assert_eq!(
            [START, END, BELOW].map(|at| b.water_value(at, true)),
            [Some(60), Some(40), Some(40)]
        );
        frames(&mut b, 800);
        assert_eq!(
            [START, END, BELOW].map(|at| b.water_value(at, false)),
            [Some(60), Some(40), Some(40)]
        );
        b.finish_me(id, Reason::Withdraw);
        let after = if dam {
            [Some(60); 3]
        } else {
            [Some(60), Some(40), Some(40)]
        };
        assert_eq!([START, END, BELOW].map(|at| b.water_value(at, true)), after);
        assert_eq!(b.water_value(HERE, false), dam.then_some(-1));
    }
}

/// 3161B60, 3162198, 3163764, 3161E64, 3162CE8 and 3163430: about the root tile of a unit, here one on the road and
/// one on the wall, for which the values are -1.
#[test]
fn nodes_ask_and_change_the_water_under_a_unit() {
    let (mut b, road, wall) = polluted(|_| {});
    let inside = node(
        "enemy_dhbow_passive_check",
        "Act31SideCheckInPolluteArea",
        &[],
    )
    .unwrap();
    let water = node(
        "enemy_dhnzzh_passive_clean_water",
        "Act31SideCheckTileInWaterArea",
        &[],
    )
    .unwrap();
    let above = node(
        "[env]effect_for_pollute",
        "Act31SideCheckRootTilePolluteValue",
        &[],
    )
    .unwrap();
    let area = node(
        "enemy_dhnzzh_passive_mark",
        "Act31SideCheckRootTilePolluteValue",
        &[],
    )
    .unwrap();
    let assign = |tile: bool, ratio: bool| {
        let fields = [
            ("_assignTilePV", json!(tile)),
            ("_assignPVRatio", json!(ratio)),
        ];
        node(
            "[env]character_in_pollute",
            "Act31SideAssignAreaPolluteValueToBB",
            &fields,
        )
        .unwrap()
    };
    for (id, on) in [(road, true), (wall, false)] {
        assert_eq!(run(&mut b, id, &inside, &[]).0, on);
        assert_eq!(run(&mut b, id, &water, &[]).0, on);
        assert_eq!(run(&mut b, id, &above, &[]).0, on);
        assert!(!run(&mut b, id, &above, &[("value", V::Number(40.))]).0);
        assert_eq!(run(&mut b, id, &above, &[("value", V::Number(39.))]).0, on);
    }
    b.pollute_area(HERE, 20);
    for (tile, ratio, value) in [
        (true, false, 40.),
        (false, false, 60.),
        (true, true, 0.4),
        (false, true, 0.6),
    ] {
        let list = assign(tile, ratio);
        assert_eq!(
            run(&mut b, road, &list, &[]).1.number("dynamic"),
            Some(value)
        );
        assert_eq!(run(&mut b, wall, &list, &[]).1.number("dynamic"), Some(-1.));
    }
    assert!(run(&mut b, road, &area, &[("value", V::Number(60.))]).0);
    assert!(!run(&mut b, road, &area, &[("value", V::Number(61.))]).0);
    // The area of the road reaches 0: it is still water, and no longer polluted.
    let clean = node(
        "enemy_dhzts_reborn_drink",
        "Act31SidePurifyAreaPollute",
        &[],
    )
    .unwrap();
    assert!(run(&mut b, wall, &clean, &[("value", V::Number(-100.))]).0);
    assert!(run(&mut b, road, &inside, &[]).0);
    assert!(run(&mut b, road, &clean, &[("value", V::Number(-100.))]).0);
    assert!(!run(&mut b, road, &inside, &[]).0);
    assert!(run(&mut b, road, &water, &[]).0);
    // Without the environment there is nothing to ask.
    b.remove_env(POLLUTED);
    assert!(!run(&mut b, road, &water, &[]).0);
    assert!(!run(&mut b, road, &clean, &[]).0);
}

#[test]
fn b4_dam_finds_the_manager_before_its_tiles_are_initialized() {
    let (mut b, id, _) = polluted(|_| {});
    let rebuild = node("trap_dhtl_s", "Act31SideTriggerRebuildAreas", &[]).unwrap();
    b.remove_env(POLLUTED);
    assert!(!run(&mut b, id, &rebuild, &[]).0);
    let (env, _) = managers(POLLUTED, &[]).unwrap();
    b.create_env(Arc::new(env), None);
    assert!(run(&mut b, id, &rebuild, &[]).0);
}

#[test]
fn b4_dhsb_checks_the_tile_behind_before_comparing() {
    let (mut b, id, _) = polluted(|_| {});
    let water = node("trap_dhsb_t_1", "Act31SideCheckTileInWaterArea", &[]).unwrap();
    let check = node("trap_dhsb_t_1", "Act31SideCheckRootTilePolluteValue", &[]).unwrap();
    for (direction, wet) in [(1, true), (2, false), (3, true), (4, false)] {
        b.unit_mut(id).direction = direction;
        assert_eq!(run(&mut b, id, &water, &[]).0, wet);
        assert_eq!(run(&mut b, id, &check, &[]).0, wet);
    }
    let threshold = [("value", V::Number(-2.))];
    b.unit_mut(id).direction = 2;
    assert!(run(&mut b, id, &check, &threshold).0); // dry: -1 > -2
    b.character_mut(id).tile.row = b.map().height as i32 - 1;
    assert!(!run(&mut b, id, &check, &threshold).0); // off map: no comparison
}

#[test]
fn b4_dhsb_queues_only_the_last_tile_per_area_until_the_water_tick() {
    let (mut b, id, _) = polluted(|_| {});
    let build = node("trap_dhtl_s", "RewriteTileOptions", &[]).unwrap();
    let pump = node("trap_dhsb_t_1", "Act31SidePumpFlowIntoOtherArea", &[]).unwrap();
    assert!(run(&mut b, id, &build, &[]).0);
    b.rebuild_pollution(HERE);
    b.unit_mut(id).direction = 1;
    let range = [("range_id", V::String("3-2".into()))];
    assert!(!run(&mut b, id, &pump, &[]).0);
    for (input, by) in [(40, 0), (41, 1), (39, 0), (0, -1)] {
        let mut b = b.clone();
        b.pollute_area(START, input - 40);
        assert!(run(&mut b, id, &pump, &range).0);
        assert_eq!(b.water_value(END, true), Some(40));
        let tile = b.pollution().unwrap().tiles.get(&END).unwrap();
        assert_eq!(tile.flush, by);
        frames(&mut b, 36);
        assert_eq!(b.water_value(END, true), Some(40 + by));
        assert_eq!(b.water_value(END, false), Some(40 + by));
        frames(&mut b, 35);
        assert_eq!(b.water_value(END, true), Some(40 + by));
    }
}

/// 3162CE8: from the wall two tiles of the road are within reach, whose area gets it once.
#[test]
fn what_dies_beside_the_water_pollutes_each_area_once() {
    let (mut b, road, wall) = polluted(|_| {});
    let near = node("enemy_dhnzzh_passive_hit", "Act31SideAddAreaPollute", &[]).unwrap();
    let own = node("enemy_dhele_enhance_addpv", "Act31SideAddAreaPollute", &[]).unwrap();
    for (id, list, board, by) in [
        (road, &near, &[("value", V::Number(3.))][..], 3),
        (wall, &near, &[("value", V::Number(3.))], 3),
        (
            wall,
            &near,
            &[("value", V::Number(3.)), ("range_radius", V::Number(0.5))],
            0,
        ),
        (road, &own, &[], 5),
        (wall, &own, &[], 0),
    ] {
        let before = b.water_value(START, true).unwrap();
        assert!(run(&mut b, id, list, board).0);
        frames(&mut b, 80);
        assert_eq!(b.water_value(START, true), Some(before + by));
    }
    assert!(b.game().unwrap().checked_result().is_ok());
    // The first tile in the circle (4,5) is a wall, not part of any area.
    b.character_mut(wall).tile = Grid { row: 4, col: 6 };
    let before = b.water_value(START, true).unwrap();
    assert!(run(&mut b, wall, &near, &[("value", V::Number(5.))]).0);
    frames(&mut b, 80);
    assert!(b.game().unwrap().checked_result().is_ok());
    assert_eq!(b.water_value(START, true), Some(before + 5));
}

/// EnvActionToUnit of this environment hears of everyone that is born, without a name.
#[test]
fn whoever_is_born_or_comes_back_is_reported() {
    #[derive(Default)]
    struct Hears(Arc<Mutex<Vec<Id>>>);
    impl Component for Hears {}
    impl Executor for Hears {
        fn changed(&self, _: &mut B, _: Part, event: Change<'_>) {
            if let Some(id) = event.target {
                assert_eq!((event.name, event.tile, event.value), ("", None, None));
                self.0.lock().unwrap().push(id);
            }
        }
    }
    let hears = Hears::default();
    let seen = hears.0.clone();
    let (mut env, effects) = managers(POLLUTED, &[]).unwrap();
    env.executors.push((false, Arc::new(hears)));
    let (mut b, first, second) = neighbours((env, effects), |_| {});
    let born = b.enemies().map(|(id, _)| id).chain([first, second]);
    for id in born {
        assert_eq!(
            seen.lock()
                .unwrap()
                .iter()
                .filter(|&&own| own == id)
                .count(),
            1
        );
    }
    b.rally_reborn(first, false);
    assert_eq!(seen.lock().unwrap().last(), Some(&first));
}

#[test]
fn the_start_must_name_tiles_and_values() {
    for bad in ["3,0", "3,0:x", "", "3,0:4|3,0:5"] {
        let bad = managers(POLLUTED, &[("init_pollut_value", V::String(bad.into()))]);
        let bad = bad.err().unwrap().to_string();
        assert!(bad.contains("init_pollut_value"), "{bad}");
    }
    assert!(managers(POLLUTED, &[]).is_ok());
}
