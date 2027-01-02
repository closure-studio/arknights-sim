//! Package a4: enemy_1571_mirbst chooses whom it follows, and where it runs to.
use super::*;
use crate::entity::{AbilityRef, Assignment, Family};
use crate::parts::ability::trace;
use crate::stage::prefab::shipped::{Shipped, shipped_selector};
use crate::stage::{AssetKind, GameData, GridPosition, Input, Run};

#[test]
fn a47_grants_the_derived_buff_before_the_distance_check() {
    let mut raw = row("enemy_nsmos[passive]", "EnemyForceTracePosition");
    raw["_useSelectorPosition"] = json!(false);
    raw["_source"] = json!("TARGET");
    raw["_maxTraceDist"] = json!(0.01);
    raw["_buffToTraceTarget"]["templateKey"] = json!("empty");
    let (list, loaded) = load_among(
        &BTreeMap::from([("empty".into(), template("empty"))]),
        json!([raw]),
        &mut None,
    );
    let list = list.unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let enemy = moving_enemy(&mut b);
    let parent = attach(&mut b, enemy, enemy);
    let mut s = b.snapshot();
    s.buff = Some(parent);
    s.target = Some(id);
    let board = b.global_board(0);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    let child = b.unit(enemy).buffs.derived(parent.uid, 0).unwrap();
    assert_eq!(child.target, id);
}

#[test]
fn a47_visual_height_uses_current_height_and_marks_only_the_next_tick() {
    let key = "enemy_nspace[reborn]";
    let mut adjust = row(key, "AdjustVisualObjectHeight");
    adjust["_newHeight"] = json!(0.5);
    adjust["_isDelta"] = json!(true);
    let actions = load(json!([adjust, row(key, "MarkEnemyHeightChanged")])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    b.enemy_mut(enemy).high = 1.;
    b.enemy_mut(enemy).height.target = -3.;
    assert!(b.run_actions(&actions, None, BUFF, &mut s));
    assert_eq!(b.enemy(enemy).height.target, -1.5);
    assert!(b.enemy(enemy).height.at_once);
    b.update_height(enemy);
    assert_eq!(b.enemy(enemy).high, 1.5);
    assert!(!b.enemy(enemy).height.at_once);
}

const TRIGGER: &str = "mirbst_m0_a[trace_trigger]";
const HOLE: &str = "mirbst_m1_t[run_hole]";

/// An enemy beside the two operators that has the tracer of the boss.
fn tracing() -> (Battle, [InstanceId; 2], InstanceId, AbilityRef) {
    let (mut b, id, other) = edited_neighbours(|_| {});
    let enemy = moving_enemy(&mut b);
    b.set_position(enemy, (8., 3.));
    b.update_current_tile(enemy, false);
    let found = Shipped::open()
        .ability(AssetKind::Enemy, "enemy_1571_mirbst", "TraceTargetAbility")
        .unwrap();
    b.unit_mut(enemy).searches = found.searches.into();
    b.set_up_searches(enemy);
    let mut specs = found.specs;
    specs.iter_mut().for_each(|spec| spec.active = true);
    let a = b.make_abilities(enemy, &specs).pop().unwrap();
    let data = Assignment {
        family: Family::General,
        signal: None,
        range: crate::engine::RangeOptions {
            id: None,
            radius: -1.,
        },
        board: Default::default(),
    };
    b.give_ability(&a, enemy, &data);
    b.attach_ability(&a, enemy, false);
    (b, [id, other], enemy, a)
}

/// Through the loader: the level of the boss with every node, selector and filter of this package.
#[test]
fn the_level_of_mirbst_loads() {
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let run = Run::load(&data, "hard_16-02", &LEVEL_INPUTS, &Input::default());
    if let Err(why) = run {
        panic!("{why}");
    }
}

/// 3298FCC: it goes for who has hurt it, and stays with them until it is forced away. 3293CF4 ends all of it.
#[test]
fn mirbst_follows_the_first_that_hurts_it() {
    let raw = row(TRIGGER, "SandboxSetEnemyTraceTarget");
    let lead = checked_node(raw.clone(), "_force");
    let mut forced = raw;
    forced["_force"] = json!(true);
    let forced = checked_node(forced, "_force");
    let off = node(
        "mirbst_t[run_controller]",
        "SandboxEnableTraceTarget",
        "_enabled",
    );
    let (mut b, [id, _], enemy, _) = tracing();
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, enemy, enemy));
    assert!(!b.run_actions(&lead, None, BUFF, &mut s));
    s.modifier = Modifier::hp(Fp::from(1), ObjectPtr::new(&b, id));
    assert_eq!(trace::current(&b, enemy), None);
    let mut never = b.clone();
    assert!(b.run_actions(&lead, None, BUFF, &mut s));
    assert_eq!(trace::current(&b, enemy), Some(id));
    // Already busy: an enemy is nobody to follow, but only a forced change asks.
    s.modifier = Modifier::hp(Fp::from(1), ObjectPtr::new(&b, enemy));
    assert!(b.run_actions(&lead, None, BUFF, &mut s));
    assert_eq!(trace::current(&b, enemy), Some(id));
    s.modifier = Modifier::hp(Fp::from(1), ObjectPtr::new(&b, id));
    assert!(b.run_actions(&forced, None, BUFF, &mut s));
    assert!(b.run_actions(&off, None, BUFF, &mut s));
    assert!(!b.run_actions(&forced, None, BUFF, &mut s));
    assert!(never.run_actions(&off, None, BUFF, &mut s));
    assert!(!never.run_actions(&lead, None, BUFF, &mut s));
    assert_eq!(trace::current(&never, enemy), None);
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&off, None, BUFF, &mut s));
}

/// 3294244: whoever has a tracer is where it wanted to be.
#[test]
fn mirbst_marks_its_way_as_done() {
    let list = node(TRIGGER, "SandboxMarkTraceReached", "_target");
    let (mut b, [id, _], enemy, a) = tracing();
    let mut s = b.snapshot();
    s.target = Some(id);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.cast_on(&a, Some(id), None, true));
    let at = b.trace_cursor_of(enemy);
    b.cursor_mut(at).marked = false;
    s.target = Some(enemy);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.cursor(at).marked);
}

/// 3336D08: by steps from the enemy on (3,8). The wall (4,5) is nearer than the road (3,3), but no way leads there.
#[test]
fn mirbst_runs_to_the_nearest_hole_that_it_can_reach() {
    let raw = row(HOLE, "AssignSpecificPositionAmongPositionListToBlackboard");
    let (mut b, _, enemy, _) = tracing();
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, enemy, enemy));
    let h = b.boards.insert(Blackboard::default());
    for (list, reachable, filter, expected) in [
        ("(3,3)|(4,5)", true, "NEAREST_TO_TARGET", Some("(3,3)")),
        ("(3,3)|(4,5)", false, "NEAREST_TO_TARGET", Some("(4,5)")),
        (
            "(3,3)|(3,6)|(3,4)",
            true,
            "NEAREST_TO_TARGET",
            Some("(3,6)"),
        ),
        (
            "(3,3)|(3,6)|(3,4)",
            true,
            "FARTHEST_TO_TARGET",
            Some("(3,3)"),
        ),
        ("(4,5)", true, "NEAREST_TO_TARGET", None),
        ("(3,3)|x", true, "NEAREST_TO_TARGET", None),
        ("", true, "NEAREST_TO_TARGET", None),
    ] {
        let mut raw = raw.clone();
        raw["_checkReachable"] = json!(reachable);
        raw["_filterType"] = json!(filter);
        let node = checked_node(raw, "_filterType");
        b.write(Some(&h), "map_position_list", V::String(list.into()));
        b.write(Some(&h), "location", V::String("old".into()));
        assert_eq!(
            b.run_actions(&node, Some(&h), BUFF, &mut s),
            expected.is_some()
        );
        let board = b.board(Some(&h));
        assert_eq!(
            board.text("location"),
            Some(expected.unwrap_or("old")),
            "{list}"
        );
    }
}

/// 2B3084C: rings around the trace target on (3,5); inside a ring the owner on (3,8) decides, except in the last.
#[test]
fn mirbst_takes_the_nearest_tiles_around_whom_it_follows() {
    let (mut b, [id, _], enemy, a) = tracing();
    let mut searches = crate::entity::Searches::default();
    let slot = shipped_selector("enemy/enemy_1571_mirbst", -81021366324012235, &mut searches);
    b.unit_mut(enemy).searches = searches.into();
    b.set_up_searches(enemy);
    let sel = b.unit(enemy).selectors[slot.0].clone();
    let filter = crate::parts::tile_filters(19).unwrap().shorten;
    let tile = |(row, col)| GridPosition { row, col };
    let given = [(3, 3), (3, 4), (3, 7), (2, 5), (3, 6), (3, 5)].map(tile);
    let mut tiles = given.to_vec();
    filter(&mut b, &sel, &mut tiles);
    assert_eq!(tiles, given);
    // Whom it follows is state of the tracer, not of the selectors that this test has replaced.
    trace::follow(&mut b, &a, id);
    filter(&mut b, &sel, &mut tiles);
    let rings = [(3, 5), (3, 6), (2, 5), (3, 4), (3, 3), (3, 7)].map(tile);
    assert_eq!(tiles, rings);
}
