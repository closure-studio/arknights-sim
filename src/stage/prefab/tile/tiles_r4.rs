use super::*;
use crate::engine::{
    Blackboard, BlackboardValue::Number, Buff, EnemyState, Flag, Fp, edited_neighbours,
};
use crate::entity::Provider;
use crate::stage::{
    GameData, GridPosition as Grid,
    map::MotionMode,
    prefab::shipped::{LEVEL_INPUTS, Shipped},
};
use serde_json::json;

fn sample(key: &str, changes: &[(&str, Value)]) -> Judged<Definition> {
    Shipped::sample(&format!("tile/{key}"), changes, |_, _, h| {
        read(key, h, &LEVEL_INPUTS)
    })
}

#[test]
fn extra_options_are_part_of_the_restore_point_and_trench_profile() {
    let (b, id, _) = edited_neighbours(|_| {});
    let at = b.grid(id);
    let prepare = |key, changes: &[(&str, Value)]| {
        sample(key, changes).map(|def| {
            let mut tile = b.tile(at).clone();
            def.class.preprocess(&mut tile);
            tile
        })
    };
    let sea = prepare("tile_deepsea", &[]).unwrap();
    assert_eq!((sea.conditions, sea.move_cost(0)), (2, 1));
    let trench = prepare("tile_trench", &[]).unwrap();
    assert_eq!(
        (trench.conditions, trench.move_cost(0), trench.move_cost(1)),
        (1, 1000, 1)
    );
    let plain = prepare("tile_trench", &[("_pathCostCategory", json!(0))]).unwrap();
    assert_eq!(plain.move_cost(1), 1000);
    assert!(prepare("tile_trench", &[("_pathCostCategory", json!(2))]).is_err());
}

#[test]
fn stairs_add_the_height_offset_only_once() {
    let at = Grid { row: 3, col: 5 };
    for (edits, offset) in [
        (vec![], 0.2),
        (vec![("_heightOffset", json!("00000000"))], 0.),
    ] {
        let def = sample("tile_stairs", &edits).unwrap();
        let (b, _, _) = edited_neighbours(|run| {
            run.stage.map.tile_mut(at).behaviours = def.behaviours;
        });
        assert_eq!(b.tile(at).height, offset);
        assert_eq!(b.tile_point(at)[2], -offset);
    }
}

fn place(run: &mut crate::stage::Run, data: &GameData, g: Grid, key: &str) {
    let def = sample(key, &[]).unwrap();
    let mut effects = crate::stage::effects::Effects::default();
    let terrain = Log::load(|log| {
        effects.terrain(
            data,
            &LEVEL_INPUTS,
            crate::parts::node::User {
                log,
                file: Path::new(&format!("data/prefabs/tile/{key}.json")),
                path: key,
            },
            def.grants.as_ref().unwrap(),
            &Blackboard::default(),
        )
    })
    .unwrap();
    run.templates.extend(effects.templates);
    let tile = run.stage.map.tile_mut(g);
    tile.class = def.class;
    tile.behaviours = def.behaviours;
    tile.terrain = Some(terrain);
}

#[test]
fn b4_quicksand_overwrites_live_cost_and_switches_only_on_change() {
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let at = Grid { row: 3, col: 5 };
    let (mut b, _, _) = edited_neighbours(|run| {
        place(run, &data, at, "tile_quicksand");
    });
    assert!(b.tile(at).class.is_fixed_dynamic());
    assert!(b.tile(at).obstacle_like(0));
    assert!(!b.switch_tile(at, 0));
    assert!(b.switch_tile(at, 1));
    assert_eq!(b.tile_mode(at), Some(1));
    b.restore_tile(at);
    assert!(!b.tile(at).obstacle_like(0));
}

#[test]
fn creep_only_spreads_to_default_neighbours_after_protection_and_without_a_blocker() {
    let key = "tile_creep";
    let field = "_creepDirectionEffects";
    let mut groups = Shipped::sample("tile/tile_creep", &[], |_, _, h| {
        let c = h.components.values().find(|c| c.name == CREEP).unwrap();
        c.data.get(field).unwrap().field.value.clone()
    });
    groups[2][1][1][0] = json!("missing_direction_effect");
    let why = sample(key, &[(field, groups)]).err().unwrap();
    assert!(
        why.iter()
            .any(|(path, _)| path.contains(field) && path.ends_with("effect")),
        "{why:?}"
    );
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let source = Grid { row: 3, col: 5 };
    let next = Grid { row: 4, col: 5 };
    let far = Grid { row: 4, col: 6 };
    let (mut b, _, _) = edited_neighbours(|run| {
        for g in [source, next, far] {
            place(run, &data, g, key);
        }
        let bb = &mut run.stage.map.tile_mut(source).board;
        bb.put("mode", Number(1.));
        bb.put("cooldown", Number(0.));
        bb.put("block_volume", Number(1.));
    });
    assert_eq!(b.tile_mode(source), Some(1));
    let id = b.bottom(source).unwrap();
    assert!(b.block_cnt(id) >= 1);
    assert!(b.trigger_tile(source));
    assert_eq!(b.tile_mode(next), Some(0));
    b.leave_character_tiles(id);
    let mut fresh = b.clone();
    assert!(fresh.switch_tile(source, 0) && fresh.switch_tile(source, 1));
    assert!(fresh.trigger_tile(source));
    assert_eq!(fresh.tile_mode(next), Some(0));
    assert!(b.trigger_tile(source));
    assert_eq!((b.tile_mode(next), b.tile_mode(far)), (Some(1), Some(0)));
    fresh.on_tick(|_, _| {});
    assert!(fresh.trigger_tile(source));
    assert_eq!(fresh.tile_mode(next), Some(1));
}

#[test]
fn deepsea_resets_on_last_departure_unless_excluded() {
    let g = Grid { row: 3, col: 5 };
    let key = "tile_deepsea";
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let (mut b, _, _) = edited_neighbours(|run| {
        place(run, &data, g, key);
        run.stage.map.tile_mut(g).board.put("dynamic", Number(1.));
    });
    let id = b.bottom(g).unwrap();
    let mask = b.tile(g).conditions;
    assert_eq!(b.tile_mode(g), Some(1));
    b.tile_mut(g).board.put("dynamic", Number(0.));
    b.tile_mut(g).conditions = 2;
    assert!(b.switch_tile(g, 2));
    for (field, value, options, mode) in [
        ("_excludeKeys", json!([b.unit_key(id)]), 2, 2),
        ("_resetTileOptions", json!(0), 2, 1),
        ("_resetTileMode", json!(0), mask, 2),
    ] {
        let mut changed = b.clone();
        changed.tile_mut(g).behaviours = sample(key, &[(field, value)]).unwrap().behaviours;
        changed.leave_character_tiles(id);
        assert_eq!(
            (changed.tile(g).conditions, changed.tile_mode(g)),
            (options, Some(mode)),
            "{field}"
        );
    }
    let mut stacked = b.clone();
    let other = stacked.bottom(Grid { row: 4, col: 5 }).unwrap();
    stacked.leave_character_tiles(other);
    stacked.character_mut(other).tile = g;
    assert!(stacked.locate_on_tile(other, false, true));
    stacked.leave_character_tiles(id);
    assert_eq!(
        (stacked.tile(g).conditions, stacked.tile_mode(g)),
        (2, Some(2))
    );
    stacked.leave_character_tiles(other);
    assert_eq!(
        (stacked.tile(g).conditions, stacked.tile_mode(g)),
        (mask, Some(1))
    );

    b.exclude_from_tile_reset(id, true);
    b.exclude_from_tile_reset(id, true);
    let mut allowed = b.clone();
    allowed.exclude_from_tile_reset(id, false);
    allowed.leave_character_tiles(id);
    assert_eq!(
        (allowed.tile(g).conditions, allowed.tile_mode(g)),
        (mask, Some(1))
    );
    b.leave_character_tiles(id);
    assert_eq!((b.tile(g).conditions, b.tile_mode(g)), (2, Some(2)));
    assert!(b.locate_on_tile(id, false, true));
    b.leave_character_tiles(id);
    assert_eq!((b.tile(g).conditions, b.tile_mode(g)), (mask, Some(1)));
}

#[test]
fn a_grid_stop_projectile_checks_the_live_woodrd_mode() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;

    let g = Grid { row: 3, col: 4 };
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let (mut b, owner, _) = edited_neighbours(|run| place(run, &data, g, "tile_woodrd"));
    for col in [4, 3] {
        let tile = b.tile_mut(Grid { row: 3, col });
        tile.highland = false;
        tile.passable |= MotionMode::Walk.bit();
    }
    let shot = b
        .launch(Launch {
            data: &Shipped::open()
                .projectile("projectile_chr_hdbell_s2_logic")
                .unwrap(),
            from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
            start: Aim::Fixed([5., 3., 0.]),
            target: Aim::Fixed([1., 3., 0.]),
        })
        .unwrap();
    let mut closed = b.clone();
    assert!(closed.switch_tile(g, 8));
    assert!(!b.tile(g).class.is_hole());
    closed.common_tick_shot(shot, Fp::from(1));
    assert_ne!(closed.instance_uid(shot), 0);
    b.common_tick_shot(shot, Fp::from(1));
    assert_eq!(b.instance_uid(shot), 0);
}

#[test]
fn woodrd_only_drops_matching_motion_and_only_initialization_sets_options() {
    let g = Grid { row: 0, col: 0 };
    let key = "tile_woodrd";
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let (mut b, _, _) = edited_neighbours(|run| {
        place(run, &data, g, key);
        run.stage.map.tile_mut(g).board.put("dynamic", Number(0.));
    });
    assert_eq!((b.tile(g).conditions, b.tile(g).cost), (32, 1000));
    let id = b.enemies().find(|(id, _)| b.alive(*id)).unwrap().0;
    b.set_position(id, g.center());
    let mut closed = b.clone();
    assert!(closed.switch_tile(g, 8));
    assert_eq!(closed.tile(g).conditions, 32);
    closed.update_current_tile(id, true);
    assert!(closed.alive(id));
    assert!(!closed.trigger_tile(g));
    assert!(closed.switch_tile(g, 0));
    assert!(closed.trigger_tile(g));
    assert!(!closed.alive(id));
    let mut walker = b.clone();
    walker.update_current_tile(id, true);
    assert!(!walker.alive(id));
    b.set_motion(id, MotionMode::Fly);
    b.update_current_tile(id, true);
    assert!(b.alive(id));
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: "lpeopl_fly_a[mark]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap();
    b.update_current_tile(id, true);
    assert!(!b.alive(id));
}

#[test]
fn ice_rechecks_on_friction_and_unsubscribes_on_leave() {
    let g = Grid { row: 0, col: 0 };
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let (mut b, _, _) = edited_neighbours(|run| place(run, &data, g, "tile_icestr"));
    let id = b.enemies().find(|(id, _)| b.alive(*id)).unwrap().0;
    let old = b.grid(id);
    b.set_position(id, g.center());
    b.give_flags(id, Provider::EpBreak, &[Flag::Frozen], true);
    let mut flying = b.clone();
    flying.set_motion(id, MotionMode::Fly);
    flying.update_current_tile(id, true);
    assert_eq!(flying.enemy(id).forced.friction, 1.);
    b.update_current_tile(id, true);
    assert_eq!(b.enemy(id).forced.friction, 0.5);
    for (on, expected) in [(false, 1.), (true, 0.5)] {
        b.give_flags(id, Provider::EpBreak, &[Flag::Frozen], on);
        b.slow_down(id, Fp::from(0));
        assert_eq!(b.enemy(id).forced.friction, expected);
    }
    let mut left = b.clone();
    left.set_position(id, old.center());
    left.update_current_tile(id, true);
    left.slow_down(id, Fp::from(0));
    assert_eq!(left.enemy(id).forced.friction, 1.);
    assert_eq!(b.enemy(id).forced.friction, 0.5);
}

#[test]
fn ice_corners_reflect_at_the_exit_and_pull_only_in_the_middle_band() {
    let corners = [
        ("tile_icetur_lb", 1., 1.),
        ("tile_icetur_lt", 1., -1.),
        ("tile_icetur_rb", -1., 1.),
        ("tile_icetur_rt", -1., -1.),
    ];
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let grid = |col| Grid {
        row: 0,
        col: col as i32,
    };
    let (mut b, _, _) = edited_neighbours(|run| {
        for (i, (key, _, _)) in corners.iter().enumerate() {
            place(run, &data, grid(i), key);
        }
    });
    let id = b.enemies().find(|(id, _)| b.alive(*id)).unwrap().0;
    b.request_state(id, EnemyState::Unbalance as i32);
    for (i, (key, x, y)) in corners.into_iter().enumerate() {
        let mut b = b.clone();
        let (u, v) = grid(i).center();
        b.set_position(id, (u - 0.4 * x, v - 0.4 * y));
        b.enemy_mut(id).forced.velocity = (-2. * x, 3. * y);
        b.update_current_tile(id, true);
        assert_eq!(b.enemy(id).forced.velocity, (2. * x, 3. * y), "{key}");
        assert_eq!(b.enemy(id).forced.force, (0., 0.));
        b.enemy_mut(id).forced.velocity = (0., 2.);
        b.set_position(id, (u + 0.25 * x, v + 0.5 * y));
        b.slow_down(id, Fp::from(0));
        assert_eq!(b.enemy(id).forced.force, (0., 0.));
        b.set_position(id, (u, v + 0.5 * y));
        b.slow_down(id, Fp::from(0));
        assert_eq!(
            b.enemy(id).forced.force,
            (x * 5. * b.enemy(id).body.mass, 0.),
            "{key}"
        );
        b.set_position(id, (u, v));
        b.slow_down(id, Fp::from(0));
        assert!(b.enemy(id).forced.velocity.0 * x * y < 0., "{key}");
    }
    let bad = sample("tile_icetur_lb", &[("_orbitCenter", json!([0, 0]))])
        .err()
        .unwrap();
    assert!(bad.iter().any(|(path, _)| path.ends_with("_orbitCenter")));
}
