use super::super::tests::{frames, managers, neighbours, node, run};
use super::*;
use crate::engine::{BlackboardValue as V, By, Reason};
use serde_json::json;

const HERE: Grid = Grid { row: 3, col: 5 };
const START: Grid = Grid { row: 3, col: 0 };
const WALL: Grid = Grid { row: 4, col: 5 };
const ALLY: Color = Some(BattleSide::Ally);
const ENEMY: Color = Some(BattleSide::Enemy);
/// What the shipped manager gives on an ally tile and on an enemy tile, to allies and to enemies.
const KEEPS: [[&str; 2]; 2] = [
    ["act27side_ally_buff[ally]", "act27side_ally_buff[enemy]"],
    ["act27side_enemy_buff[ally]", "act27side_enemy_buff[enemy]"],
];

/// The board of level_act27side_02 with these entries over it.
fn board(over: &[(&'static str, V)]) -> Vec<(&'static str, V)> {
    let mut board = vec![
        ("remaining_respawn_time", V::Number(1.)),
        ("damage_scale", V::Number(1.5)),
        ("damage_resistance", V::Number(0.75)),
        ("ep_damage", V::Number(350.)),
        ("enemy_damage", V::Number(0.)),
        ("ally_damage", V::Number(250.)),
        ("duration", V::Number(999.)),
    ];
    board.retain(|(key, _)| over.iter().all(|own| own.0 != *key));
    board.extend_from_slice(over);
    board
}
fn painted(over: &[(&'static str, V)]) -> (B, Id, Id) {
    neighbours(managers(PAINT, &board(over)).unwrap(), |_| {})
}
/// Of which tile and which side `id` has the buff.
fn kept(b: &B, id: Id) -> Vec<(usize, usize)> {
    let each = (0..2).flat_map(|tile| (0..2).map(move |side| (tile, side)));
    let has = |&(tile, side): &(usize, usize)| {
        let count = b.enabled_buffs(id, KEEPS[tile][side], By::Anyone).count();
        assert!(count < 2);
        count == 1
    };
    each.filter(has).collect()
}
fn color(b: &B, at: Grid) -> Color {
    b.tile_color(at).unwrap()
}
/// After how many frames `at` has another color.
fn turns(b: &mut B, at: Grid) -> u32 {
    let old = color(b, at);
    (1..200)
        .find(|_| {
            frames(b, 1);
            color(b, at) != old
        })
        .unwrap()
}

fn shpkg(b: &mut B, owner: Id, key: &str, at: Grid) -> crate::entity::PartRef {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::{Aim, PartRef};
    let data = crate::stage::prefab::shipped::Shipped::open()
        .projectile(key)
        .unwrap();
    let index = data
        .parts
        .iter()
        .position(|(name, _)| name.ends_with("HitBehaviour"))
        .unwrap();
    let projectile = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
            start: Aim::Tile(b.grid(owner)),
            target: Aim::Tile(at),
        })
        .unwrap();
    b.shot_mut(projectile).reached = true;
    PartRef { projectile, index }
}

#[test]
fn b4_shpkg_burst_waits_once_then_skips_to_the_first_enemy_column() {
    let (mut b, owner, _) = painted(&[]);
    let part = shpkg(&mut b, owner, "projectile_enemy_shpkg_3", HERE);
    let class = b.shot(part.projectile).parts[part.index].class.clone();
    for side in [ENEMY, ALLY] {
        let mut b = b.clone();
        b.paint_tile(HERE, side);
        class.tick(&mut b, part, Fp::from(1));
        assert!(!b.shot(part.projectile).stopped);
        class.tick(&mut b, part, Fp::from(1));
        assert_eq!(b.shot(part.projectile).stopped, side == ALLY);
        class.tick(&mut b, part, Fp::from(1));
        assert!(b.shot(part.projectile).stopped);
    }
}

#[test]
fn b4_shpkg_ray_paints_one_row_per_selection_in_the_initial_column() {
    let (mut b, owner, _) = painted(&[]);
    let part = shpkg(&mut b, owner, "projectile_enemy_shpkg_2", HERE);
    let shot = part.projectile;
    let class = b.shot(shot).parts[part.index].class.clone();
    let paint = node(
        "enemy_ymshp_dye",
        "Act27sideModifyTileCachedSideType",
        &[("_useTileInSnapShot", json!(true))],
    )
    .unwrap();
    b.shot_mut(shot).payload.actions[crate::entity::ProjectileEvent::HitTile as usize] = paint;
    b.shot_mut(shot).position[0] += 1.;
    let mut missing = b.clone();
    missing.remove_env(PAINT);
    // 2EC13F8: replacing the manager does not retarget a shot already in flight.
    missing.create_env(b.env(PAINT).unwrap().def.clone(), None);
    class.tick(&mut missing, part, Fp::from(1));
    assert!(missing.shot(shot).stopped);
    for row in (0..b.stage().map.height as i32).rev() {
        assert_eq!(color(&b, HERE), if row < HERE.row { ENEMY } else { None });
        class.tick(&mut b, part, Fp::from(1));
        assert!(!b.shot(shot).stopped);
    }
    class.tick(&mut b, part, Fp::from(1));
    assert!(b.shot(shot).stopped);
}

#[test]
fn initial_paint_waits_for_playing() {
    let (mut b, _, _) = painted(&[("init_ally_tiles", V::String("(3,5)".into()))]);
    b.change_color(HERE, None);
    b.emit(BattleEvent::GameStart, None, Arg::Nothing);
    assert_eq!(color(&b, HERE), None);
    b.emit(BattleEvent::Playing, None, Arg::Nothing);
    assert_eq!(color(&b, HERE), ALLY);
}

/// 28256E4, 2825A30, 2829964 and 2824088: a tile without a color takes one at once, any other the next time that it
/// looks, and it loses it after its duration. Whoever stands on it has what its color gives.
#[test]
fn a_tile_has_a_color_for_a_while_and_changes_it_when_it_looks() {
    let start = [
        ("init_ally_tiles", V::String("(3,5)|(3,0)|(3,6)".into())),
        ("init_enemy_tiles", V::String("(3,6)".into())),
    ];
    let (mut b, id, wall) = painted(&start);
    assert_eq!([HERE, WALL].map(|at| color(&b, at)), [ALLY, None]);
    // tile_start never has one, and the second list came to a tile with one.
    assert_eq!(b.tile_color(START), None);
    assert_eq!(color(&b, Grid { row: 3, col: 6 }), ENEMY);
    assert_eq!(kept(&b, id), [(0, 0)]);
    assert_eq!(kept(&b, wall), []);
    let copy = b.clone();
    b.paint_tile(WALL, ENEMY);
    assert_eq!((color(&b, WALL), kept(&b, wall)), (ENEMY, vec![(1, 0)]));
    assert_eq!((color(&copy, WALL), kept(&copy, wall)), (None, vec![]));
    let hp = b.unit(id).hp;
    b.paint_tile(HERE, ENEMY);
    assert_eq!((color(&b, HERE), kept(&b, id)), (ALLY, vec![(0, 0)]));
    assert!(turns(&mut b, HERE) <= 6);
    assert_eq!((color(&b, HERE), kept(&b, id)), (ENEMY, vec![(1, 0)]));
    // `once` gives it 250 magical damage without a source, which its resistance lessens.
    assert!(b.unit(id).hp < hp);
    // Nothing happens to what has this color already.
    let hp = b.unit(id).hp;
    b.paint_tile(HERE, ENEMY);
    frames(&mut b, 12);
    assert_eq!((b.unit(id).hp >= hp, kept(&b, id)), (true, vec![(1, 0)]));

    let (mut b, id, _) = painted(&[start[0].clone(), ("duration", V::Number(1.))]);
    assert_eq!((color(&b, HERE), kept(&b, id)), (None, vec![]));
    // It looks every 6 frames as long as it has a color.
    b.paint_tile(HERE, ALLY);
    assert_eq!((turns(&mut b, HERE), color(&b, HERE)), (30, None));
    assert_eq!(kept(&b, id), []);
    b.paint_tile(HERE, ALLY);
    frames(&mut b, 8);
    b.paint_tile(HERE, ENEMY);
    assert_eq!((turns(&mut b, HERE), color(&b, HERE)), (4, ENEMY));
    frames(&mut b, 8);
    // The last one who asks counts, and the duration starts anew: it ends 38 frames after the change.
    b.paint_tile(HERE, ALLY);
    b.paint_tile(HERE, ENEMY);
    assert_eq!((turns(&mut b, HERE), color(&b, HERE)), (34, None));
    b.paint_tile(HERE, ENEMY);
    b.paint_tile(HERE, None);
    assert_eq!((turns(&mut b, HERE), color(&b, HERE)), (6, None));
}

/// 2824FD4, 2825B78, 282662C, 282685C and 28249B0.
#[test]
fn a_unit_takes_the_color_of_its_tile_when_it_is_told_to() {
    let (mut b, id, _) = painted(&[("enemy_damage", V::Number(10.))]);
    let walks = |b: &B, id| b.is_enemy(id) && b.alive(id) && b.root_tile(id).is_some();
    let enemy = b.enemies().map(|(id, _)| id).find(|&id| walks(&b, id));
    let enemy = enemy.expect("one on the road");
    let at = b.root_tile(enemy).unwrap();
    let hp = b.unit(enemy).hp;
    b.paint_tile(at, ALLY);
    assert_eq!(kept(&b, enemy), [(0, 1)]);
    assert!(b.unit(enemy).hp < hp);
    // It flies off, and comes down again.
    let told = |b: &mut B, name| b.trigger_unit_env(PAINT, name, enemy, None);
    b.enemy_mut(enemy).motion = MotionMode::Fly;
    told(&mut b, Some("name"));
    assert_eq!(kept(&b, enemy), [(0, 1)]);
    told(&mut b, None);
    assert_eq!(kept(&b, enemy), []);
    b.enemy_mut(enemy).motion = MotionMode::Walk;
    let hp = b.unit(enemy).hp;
    told(&mut b, None);
    assert_eq!((kept(&b, enemy), b.unit(enemy).hp), (vec![(0, 1)], hp));
    // Whoever stands on the tile does not matter to it, unlike to a character that is not the first one there.
    b.switch_side(enemy, BattleSide::Ally);
    assert_eq!(kept(&b, enemy), [(0, 0)]);
    b.switch_side(enemy, BattleSide::Neutral);
    assert_eq!(kept(&b, enemy), []);
    b.switch_side(enemy, BattleSide::Enemy);
    assert_eq!(kept(&b, enemy), [(0, 1)]);
    // 2823CA4: one that has gone is none of its guests any more.
    b.finish_me(enemy, Reason::Other);
    assert_eq!(kept(&b, enemy), []);
    told(&mut b, None);
    assert_eq!(kept(&b, enemy), []);

    b.paint_tile(HERE, ALLY);
    assert_eq!(kept(&b, id), [(0, 0)]);
    b.emit(BattleEvent::RallypointDead, Some(id), Arg::Nothing);
    assert_eq!(kept(&b, id), []);
    // The table has it until the next frame, where the dictionary of native throws.
    let mut copy = b.clone();
    copy.emit(BattleEvent::RallypointReborn, Some(id), Arg::Nothing);
    assert!(copy.game().unwrap().checked_result().is_err());
    frames(&mut b, 1);
    b.emit(BattleEvent::RallypointReborn, Some(id), Arg::Nothing);
    assert_eq!(kept(&b, id), [(0, 0)]);
    assert!(b.game().unwrap().checked_result().is_ok());
}

/// 28256E4 and 282419C: each ally tile makes trap_123_stmbot come back sooner, as long as it waits for that.
#[test]
fn a_new_ally_tile_brings_the_bot_back_sooner() {
    let env = managers(PAINT, &board(&[])).unwrap();
    let (mut b, id, wall) = neighbours(env, |run| run.squad[1].member.character = BOT.into());
    let card = b.card_of(wall).unwrap();
    let left = |b: &B| b.card(card).remaining;
    b.paint_tile(HERE, ALLY);
    assert_ne!(b.card(card).state, CardState::Respawning);
    assert!(b.withdraw(wall, false, true, false));
    assert_eq!(b.card(card).state, CardState::Respawning);
    let before = left(&b).unwrap();
    b.paint_tile(WALL, ENEMY);
    assert_eq!(left(&b), Some(before));
    b.paint_tile(Grid { row: 3, col: 4 }, ALLY);
    assert_eq!(left(&b), Some(before - Fp::from(1)));
    assert_eq!(b.card(card).buffs.len(), 0);
    assert!(b.alive(id));
}

/// 315EBD4, 315F188 and 31609D8.
#[test]
fn the_nodes_paint_tiles() {
    let class = "Act27sideModifyTileCachedSideType";
    let (mut b, id, _) = painted(&[]);
    b.paint_tile(WALL, ALLY);
    let own = node("enemy_ymshp_dye", class, &[]).unwrap();
    let around = node("trap_bigbtle[hit_counter]", class, &[]).unwrap();
    let snapshot = [("_useTileInSnapShot", json!(true))];
    let snapshot = node("clear_tile_side", class, &snapshot).unwrap();
    let bar = "Act27sideAddTilesToEnemySideBlackList";
    let bar = node("stmpq_s_passive", bar, &[]).unwrap();
    let turn = "Act27sideModifyAllAllyTileCachedSideType";
    let turn = node("enemy_shpkg_burst_start", turn, &[]).unwrap();
    let range = [("range_id", V::String("1-1".into()))];
    assert!(run(&mut b, id, &own, &range).0);
    assert_eq!(color(&b, HERE), ENEMY);
    // Without a range it succeeds, and does nothing.
    let next = b.footprint("1-1", HERE, b.unit(id).direction);
    assert!(next.len() > 1 && next.contains(&HERE), "{next:?}");
    let count = |b: &B, color| {
        let is = |&at: &Grid| b.tile_color(at) == Some(color);
        b.all_tiles().filter(is).count()
    };
    assert!(run(&mut b, id, &around, &[]).0);
    assert_eq!([ALLY, ENEMY].map(|color| count(&b, color)), [1, 1]);
    assert!(run(&mut b, id, &around, &range).0);
    frames(&mut b, 6);
    let on_map = next.iter().filter(|&&at| b.tile_color(at).is_some());
    let on_map = on_map.count();
    assert_eq!(count(&b, ALLY), 1 + on_map);
    // Its own tile keeps its color, whoever asks.
    assert!(run(&mut b, id, &snapshot, &[]).0);
    assert!(!run(&mut b, id, &bar, &[]).0);
    assert!(run(&mut b, id, &bar, &range).0);
    frames(&mut b, 6);
    assert_eq!(color(&b, HERE), ALLY);
    assert!(run(&mut b, id, &turn, &[]).0);
    frames(&mut b, 6);
    let colors = [ALLY, ENEMY].map(|color| count(&b, color));
    assert_eq!(colors, [on_map, 1]);
    b.remove_env(PAINT);
    for list in [&own, &around, &snapshot, &bar, &turn] {
        assert!(!run(&mut b, id, list, &range).0);
    }
}

/// 28272BC, which Act27SideChecker asks.
#[test]
fn an_owner_stands_on_a_color_only_as_a_guest() {
    let (mut b, id, _) = painted(&[]);
    let on = |b: &B| [ALLY, ENEMY, None].map(|color| b.stands_on(id, color));
    assert_eq!(on(&b), [false, false, true]);
    b.paint_tile(HERE, ENEMY);
    assert_eq!(on(&b), [false, true, false]);
    let mut barred = b.clone();
    barred.bar_paint(HERE);
    assert_eq!(on(&barred), [false; 3]);
    b.emit(BattleEvent::UnitFinish, Some(id), Arg::Nothing);
    assert_eq!(on(&b), [false; 3]);
    barred.remove_env(PAINT);
    assert_eq!(on(&barred), [false; 3]);
}

#[test]
fn a_paint_plan_names_tiles_and_is_not_of_another_mode() {
    let of = |key, value| managers(PAINT, &board(&[(key, value)])).err();
    for bad in ["3,5", "(3,5", "(3;5)", "(3,5),(3,6)"] {
        for key in START_KEYS {
            let bad = of(key, V::String(bad.into())).unwrap().to_string();
            assert!(bad.contains(key), "{bad}");
        }
    }
    for key in GAME_CITY {
        assert!(of(key, V::Number(1.)).unwrap().to_string().contains(key));
    }
    assert!(of("init_ally_tiles", V::String("(3,5)|(3,6)|".into())).is_none());
}
