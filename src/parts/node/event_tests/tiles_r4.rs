use super::*;
use crate::entity::BattleSide;
use crate::parts::tile::{Night, TileClass};
use std::sync::Arc;

#[test]
fn a_draw_free_literal_tile_effect_needs_no_global_index() {
    let mut raw = row("enemy_stmkgt_s[range_effect]", "CreateTileEffect");
    load(json!([raw])).unwrap();
    for key in ["marcil_skill_03_range_01", "not_indexed", ""] {
        raw["_effectKey"] = json!(key);
        let why = load(json!([raw])).unwrap_err().to_string();
        assert!(why.contains(key) && why.contains("_effectKey"), "{why}");
    }
}

#[test]
fn b2x_dsjarc_uses_the_snapshot_tiles_live_mode_before_exclusion() {
    let mut raw = row(
        "enemy_dsjarc[trench_filter]",
        "CheckDynamicBuffTileModeInEnum",
    );
    let include = checked_node(raw.clone(), "_modes");
    raw["_exclude"] = json!(true);
    let exclude = load(json!([raw])).unwrap();
    let data = crate::stage::GameData::open(Path::new("data/gamedata")).unwrap();
    let run =
        crate::stage::Run::load(&data, "act22side_02", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let g = b
        .all_tiles()
        .find(|&g| &*b.tile(g).key == "tile_reedf")
        .unwrap();
    let mut s = b.snapshot();
    assert!(!b.run_actions(&exclude, None, BUFF, &mut s));
    s.tile = b.all_tiles().find(|&g| b.tile_mode(g).is_none());
    assert!(s.tile.is_some());
    assert!(!b.run_actions(&exclude, None, BUFF, &mut s));
    s.tile = Some(g);
    for mode in [0, 2] {
        if mode != 0 {
            assert!(b.switch_tile(g, mode));
        }
        assert_eq!(b.run_actions(&include, None, BUFF, &mut s), mode == 0);
        assert_eq!(b.run_actions(&exclude, None, BUFF, &mut s), mode != 0);
    }
}

#[test]
fn night_map_verifies_the_owner_from_a_fixed_side() {
    let list = node(
        "night_map_default_buff",
        "VerifyTargetWithCertainSource",
        "_sourceType",
    );
    let (mut b, id, _, mut s) = owner();
    s.source = None;
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    b.unit_mut(id).side = BattleSide::Enemy;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn night_map_requires_all_live_root_bits() {
    let mut row = row("night_map_enemy", "CheckRootTileAdvBuildableMask");
    let night = checked_node(row.clone(), "_buildableMask");
    row["_buildableMask"] = json!("NIGHT, DEFAULT");
    let both = load(json!([row])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let g = b.root_tile(id).unwrap();
    b.tile_mut(g).conditions = 8;
    assert!(b.run_actions(&night, None, BUFF, &mut s));
    assert!(!b.run_actions(&both, None, BUFF, &mut s));
    b.tile_mut(g).conditions |= 1;
    assert!(b.run_actions(&both, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&night, None, BUFF, &mut s));
}

#[test]
fn highland_sets_matching_marks_only_on_an_enemy_buff_owner() {
    let list = node(
        "trap_ymdgct_block_condition",
        "SetEnemySpecialBlockCondition",
        "_type",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.blockable(id, enemy));
    for target in [enemy, id] {
        b.add_buff(
            target,
            Some(id),
            crate::engine::Buff {
                key: "highland_block_mark".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(b.blockable(id, enemy), target == id);
    }
}

#[test]
fn highland_checks_route_not_live_motion_and_limit_before_distance() {
    let mode = node("trap_ymdgct_highland", "CheckRouteMotionMode", "_mode");
    let distance = node(
        "trap_ymdgct_highland",
        "FilterDistanceToRootTile",
        "_condType",
    );
    let (mut b, id, _, mut s) = owner();
    assert!(!b.run_actions(&mode, None, BUFF, &mut s));
    let target = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, target, id));
    let cursor = b.main_cursor(target);
    assert!(b.run_actions(&mode, None, BUFF, &mut s));
    Arc::make_mut(&mut b.cursor_mut(cursor).data).mode = MotionMode::Fly;
    assert!(!b.run_actions(&mode, None, BUFF, &mut s));
    let (x, y) = b.root_tile(target).unwrap().center();
    for (delta, ok) in [(0.3, false), (0.31, true)] {
        b.enemy_mut(target).place((x + delta, y));
        assert_eq!(b.run_actions(&distance, None, BUFF, &mut s), ok);
    }
    b.enemy_mut(target).registered = None;
    assert!(!b.run_actions(&distance, None, BUFF, &mut s));
}

#[test]
fn overlapping_night_map_lights_have_independent_cell_counts_and_restore_data() {
    let events = &template("night_map_trap_token")["eventToActions"];
    let on = checked_node(events["ON_BUFF_START"][0].clone(), "_advancedBuildableMask");
    let off = load(events["ON_BUFF_FINISH"].clone()).unwrap();
    let (mut b, id, _, mut s) = owner();
    let g = b.grid(id);
    let original = b.tile(g).conditions;
    Night.init(&mut b, g);
    assert_eq!(b.tile(g).conditions, 8);
    let mut one = b.clone();
    for (battle, copies) in [(&mut one, 1), (&mut b, 2)] {
        for _ in 0..copies {
            assert!(battle.run_actions(&on, None, BUFF, &mut s));
        }
        assert_eq!(battle.tile(g).conditions, 1);
        assert!(battle.run_actions(&off, None, BUFF, &mut s));
    }
    assert_eq!(one.tile(g).conditions, 8);
    assert_eq!(b.tile(g).conditions, 1);
    assert!(b.run_actions(&off, None, BUFF, &mut s));
    assert_eq!(b.tile(g).conditions, 8);
    b.restore_tile(g);
    assert_eq!(b.tile(g).conditions, original);
}

const HOLE: &str = "ymghol_m0_a[effect]";

/// 32BDBA8, 299B2C4: the hole ends the effect that its own template left on its tile.
#[test]
fn a_hole_takes_its_effect_off_the_tile_that_holds_it() {
    let data = crate::stage::GameData::open(Path::new("data/gamedata")).unwrap();
    let run =
        crate::stage::Run::load(&data, "act44side_07", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let holds = |b: &Battle, id| {
        let g = b.root_tile(id).unwrap();
        b.has_tile_effect(g, "enemy_ymghol_buff_01")
    };
    // The buff starts in the tick after the one that gives it.
    let hole = super::svash2::walker(&mut b, |b, id| {
        b.enemy(id).prefab_key() == "enemy_10115_ymghol" && holds(b, id)
    });
    b.remove_buffs_of(hole, Some(hole), Some(HOLE), true);
    b.finish_buffs(hole);
    assert!(!holds(&b, hole));
}

#[test]
fn only_an_effect_that_the_template_itself_holds_ends_without_a_global_index() {
    let read = |raw: Value| {
        let mut create = row("enemy_hymwr_t", "CreateBuff");
        create["_buff"]["templateKey"] = json!(HOLE);
        let known = BTreeMap::from([(HOLE.to_owned(), raw)]);
        load_among(&known, json!([create]), &mut None).0
    };
    let raw = template(HOLE);
    read(raw.clone()).unwrap();
    let mut loose = raw.clone();
    loose["eventToActions"]["ON_BUFF_START"][0]["_holdIt"] = json!(false);
    let mut other = raw;
    // As visual, but nobody here holds it.
    other["eventToActions"]["ON_BUFF_FINISH"][0]["_effectKey"] = json!("enemy_ymghol_2_buff_01");
    for changed in [loose, other] {
        let why = read(changed).unwrap_err().to_string();
        assert!(why.contains("require effects/index.json"), "{why}");
    }
}
