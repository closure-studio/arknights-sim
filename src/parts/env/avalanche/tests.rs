//! act46side_01: a trap on (5, 3) that looks down sweeps the columns 3 to 6 of the rows 1 to 5. At the end of it are
//! forbidden tiles, but for a wall on (2, 6).
use super::super::tests::{DATA, frames, node, run};
use super::*;
use crate::engine::{BlackboardValue as V, By};
use crate::entity::EnemyState;
use crate::stage::squad::{Input, Member, Operation};
use crate::stage::{Run, prefab::shipped::LEVEL_INPUTS};
use serde_json::json;

const TANK: &str = "char_201_moeshd";
const GUARD: &str = "char_208_melan";
const DUAL: &str = "char_283_midn";
const SHIELD: &str = "char_209_ardign";
const HOST: Grid = at(5, 3);

const fn at(row: i32, col: i32) -> Grid {
    Grid { row, col }
}
/// The stage with an operator on each of the tiles, all of whom look to the right.
fn field(squad: &[(&str, Grid)], edit: impl FnOnce(&mut Run)) -> B {
    let member = |(card, &(character, _)): (u32, &(&str, Grid))| Member {
        card,
        character: character.into(),
        phase: 1,
        level: 55,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let operation = |(card, &(_, tile)): (u32, &(&str, Grid))| Operation {
        stamp: 0,
        op: 0,
        card,
        tile,
        direction: 1,
    };
    let input = Input {
        squad: (101..).zip(squad).map(member).collect(),
        operations: (101..).zip(squad).map(operation).collect(),
    };
    let mut run = Run::load(&DATA, "act46side_01", &LEVEL_INPUTS, &input).unwrap();
    (run.initial, run.cap) = (99, 99);
    edit(&mut run);
    let mut b = B::new(0);
    b.start_game(run.into());
    // char_born waits for a second.
    frames(&mut b, 60);
    b
}
fn who(b: &B, tile: Grid) -> Option<&str> {
    b.bottom(tile).map(|id| b.unit_key(id))
}
fn has(b: &B, id: Id, key: &str) -> bool {
    b.enabled_buffs(id, key, By::Anyone).count() > 0
}
fn sp(b: &B) -> Fp {
    b.unit(b.bottom(HOST).unwrap()).sp.value()
}
/// A new enemy on `tile`.
fn enemy(b: &mut B, tile: Grid) -> Id {
    let wait = || crate::engine::scheduler::summon::RuntimeSpawn {
        host: None,
        start: tile,
        end: at(4, 9),
        mode: MotionMode::Walk,
        wait: 9_999.,
        offset: 0.,
        avoid_highland: false,
        custom: None,
        grant: None,
        spawn: Default::default(),
    };
    b.spawn_runtime(MAIN, "enemy_10138_xdsnow", wait()).unwrap()
}

/// 2895178, 28954A0, 2895DBC and 2895A00.
#[test]
fn the_stage_says_where_avalanches_go() {
    let squad = [(TANK, at(4, 4)), (GUARD, at(4, 7))];
    let b = field(&squad, |_| {});
    let index = |tile| b.avalanche_index(tile);
    assert_eq!(index(HOST), Some(1));
    assert_eq!(index(at(2, 6)), Some(1));
    assert_eq!(index(at(4, 7)), Some(-1));
    assert_eq!(index(at(-1, 3)), Some(-1));
    let own = b.slopes().unwrap();
    let area = own.areas.get(&1).unwrap();
    assert_eq!((own.sp, area.direction), (3, 2));
    assert_eq!(area.host.lock(&b), b.bottom(HOST));
    let members: Vec<_> = area.characters.iter().map(|own| own.0.lock(&b)).collect();
    assert_eq!(members, [b.bottom(at(4, 4))]);
    // Only who has come into the area gives it `char_sp`, after a second.
    let alone = field(&squad[1..], |_| {});
    assert_eq!(sp(&b) - sp(&alone), Fp::from(3));
    // The state of a tile can turn it off.
    let off = field(&squad, |run| {
        let tile = run.stage.map.tile_mut(at(4, 4));
        tile.board.put("avalanche_state", V::Number(0.));
    });
    assert_eq!(off.avalanche_index(at(4, 4)), Some(-1));
    assert_eq!(sp(&off), sp(&alone));
}

/// 289721C, 2896520, 2896844 and 2897A50.
#[test]
fn an_avalanche_moves_a_line_from_its_front() {
    let mut b = field(
        &[
            (TANK, at(4, 4)),
            (GUARD, at(3, 4)),
            (DUAL, at(4, 6)),
            (SHIELD, at(3, 6)),
        ],
        |_| {},
    );
    let ids = [at(4, 4), at(3, 4), at(4, 6), at(3, 6)].map(|tile| b.bottom(tile).unwrap());
    let shield = b.unit(ids[3]).max_hp();
    b.unit_mut(ids[3]).hp = shield / Fp::from(2);
    let direction = b.unit(ids[2]).direction;
    // No operator can be on (2, 4), so neither of the first two moves, and only the first one has more than 5000.
    let mut held = b.clone();
    held.unit_mut(ids[1]).hp = Fp::from(6000);
    held.start_avalanche(HOST);
    assert!(!held.alive(ids[0]) && has(&held, ids[1], "stun"));
    assert_eq!(held.unit(ids[1]).hp, Fp::from(1000));
    // Without that they are gone before anyone looks at their tile.
    b.start_avalanche(HOST);
    assert_eq!(who(&b, at(3, 4)), Some(TANK));
    assert_eq!(who(&b, at(4, 4)), None);
    // (2, 6) is a wall, on which an avalanche leaves whoever comes. The one behind takes the place.
    assert_eq!(who(&b, at(2, 6)), Some(SHIELD));
    assert_eq!(who(&b, at(3, 6)), Some(DUAL));
    assert_eq!(who(&b, at(4, 6)), None);
    let [front, back] = [at(2, 6), at(3, 6)].map(|tile| b.bottom(tile).unwrap());
    assert_eq!(b.unit(back).direction, direction);
    // Half of 2130 with 12% from a talent, and all of 1653, less 750.
    assert!(b.unit(front).hp.near(Fp::from_float(442.8)));
    assert_eq!(b.unit(back).hp, Fp::from(903));
    // They have not come anew.
    frames(&mut b, 1);
    assert!(!has(&b, back, "env_act46side[char_born]"));
}

/// 289A3CC and 289A598: whoever stands behind a blocker is safe until it goes.
#[test]
fn a_blocker_shelters_the_tiles_after_it() {
    let mut b = field(&[(TANK, at(4, 6)), (DUAL, at(4, 5))], |_| {});
    let [safe, other] = [at(4, 6), at(4, 5)].map(|tile| b.bottom(tile).unwrap());
    let block = |own| {
        node(
            "trap_xdmac3_s",
            "Act46SideOnBlockChanged",
            &[("_isActivate", json!(own))],
        )
    };
    assert!(run(&mut b, safe, &block(true).unwrap(), &[]).0);
    let mut open = b.clone();
    b.start_avalanche(HOST);
    assert_eq!(who(&b, at(4, 6)), Some(TANK));
    assert!(has(&b, safe, "env_act46side[blocker]"));
    assert_eq!(b.unit(safe).hp, b.unit(safe).max_hp());
    assert_eq!(who(&b, at(3, 5)), Some(DUAL));
    assert!(!b.bottom(at(4, 5)).is_some_and(|id| id == other));
    assert!(run(&mut open, safe, &block(false).unwrap(), &[]).0);
    open.start_avalanche(HOST);
    assert_eq!(who(&open, at(3, 6)), Some(TANK));
    assert_eq!(
        open.slopes()
            .unwrap()
            .areas
            .get(&1)
            .unwrap()
            .blockers
            .iter()
            .count(),
        0
    );
}

/// 2896D7C and 28962CC, through the buff of the environment.
#[test]
fn an_enemy_gives_its_mass_and_is_swept_away() {
    let mut b = field(&[], |_| {});
    let before = sp(&b);
    let mut out = b.clone();
    let far = enemy(&mut out, at(4, 7));
    assert_eq!(sp(&out), before);
    let id = enemy(&mut b, at(4, 5));
    let mass = b.unit(id).mass_level();
    assert!(mass >= 1);
    assert_eq!(sp(&b) - before, Fp::from(mass));
    for (b, id, swept) in [(&mut b, id, true), (&mut out, far, false)] {
        b.unit_mut(id).hp = Fp::from(20_000);
        b.start_avalanche(HOST);
        let (x, y) = b.enemy(id).forced.velocity;
        assert_eq!(
            (x == 0. && y < 0., b.unit(id).hp < Fp::from(20_000)),
            (swept, swept)
        );
    }
    // It leaves the area with its tile.
    let count = |b: &B| {
        b.slopes()
            .unwrap()
            .areas
            .get(&1)
            .unwrap()
            .enemies
            .iter()
            .count()
    };
    assert_eq!(count(&b), 1);
    b.set_position(id, (7., 4.));
    b.update_current_tile(id, true);
    assert_eq!((b.grid(id), count(&b)), (at(4, 7), 0));
}

/// 289AB48, 289AE60, 316C940, 316D728 and 316DA08.
#[test]
fn nodes_ask_the_area_that_their_target_is_in() {
    let b = field(&[(TANK, at(4, 4)), (GUARD, at(4, 7))], |_| {});
    let host = b.bottom(HOST).unwrap();
    let ids = [at(4, 4), at(4, 7)].map(|tile| b.bottom(tile).unwrap());
    let load = |template, class| node(template, class, &[]).unwrap();
    for (id, inside) in ids.into_iter().zip([true, false]) {
        let charge = load("enemy_iceball_s[sp]", "Act46SideAddAreaSP");
        // The board, the node, and `char_sp` for less than 0.
        for (board, more) in [
            (vec![("sp", V::Number(2.))], 2),
            (vec![], 1),
            (vec![("sp", V::Number(-1.))], 3),
        ] {
            let mut b = b.clone();
            let before = sp(&b);
            assert_eq!(run(&mut b, id, &charge, &board).0, inside);
            assert_eq!(sp(&b) - before, Fp::from(if inside { more } else { 0 }));
        }
        let mut b = b.clone();
        let index = load(
            "env_act46side[common]",
            "Act46SideAssignAvalancheAreaIndexToBB",
        );
        let (done, board) = run(&mut b, id, &index, &[]);
        let found = board
            .int("avalancheAreaIndex")
            .or(board.int("curAreaIndex"));
        assert_eq!((done, found), (true, Some(if inside { 1 } else { -1 })));
        let ban = |own| {
            node(
                "trap_xdmac2_s",
                "Act46SideBanAreaSkill",
                &[("_isBan", json!(own))],
            )
            .unwrap()
        };
        assert_eq!(run(&mut b, id, &ban(true), &[]).0, inside);
        // The buffs of both statuses only add one, and take it away.
        assert_eq!(has(&b, host, "env_act46side[no_skill]"), inside);
        assert_eq!(run(&mut b, id, &ban(false), &[]).0, inside);
        assert!(!has(&b, host, "env_act46side[no_skill]"));
        let shown = load("trap_xdice1_s_fx", "Act46SideCreateAreaGridFx");
        assert_eq!(run(&mut b, id, &shown, &[]).0, inside);
        let start = load("trap_xdice1_p", "Act46SideTriggerAvalanche");
        assert!(run(&mut b, id, &start, &[]).0);
        assert_eq!(who(&b, at(3, 4)).is_some(), inside);
    }
}

/// 289A140: anywhere on the map, by one tile in the direction of whoever does it, and never with others.
#[test]
fn a_push_from_outside_moves_one_operator_alone() {
    let mut b = field(
        &[(TANK, at(4, 7)), (GUARD, at(4, 8)), (DUAL, at(3, 7))],
        |_| {},
    );
    let ids = [at(4, 7), at(4, 8), at(3, 7)].map(|tile| b.bottom(tile).unwrap());
    let push = node(
        "enemy_xdelk_s",
        "Act46SideAvalancheForCharacterFromOutside",
        &[("_sourceType", json!("BUFF_OWNER"))],
    )
    .unwrap();
    // The first one looks at the second one, and the third at an empty tile.
    let (mut held, id) = (b.clone(), ids[0]);
    assert!(!run(&mut held, id, &push, &[]).0);
    assert!(!held.alive(id) && held.alive(ids[1]));
    assert!(run(&mut b, ids[2], &push, &[]).0);
    assert_eq!(who(&b, at(3, 8)), Some(DUAL));
    assert_eq!(b.unit(b.bottom(at(3, 8)).unwrap()).hp, Fp::from(903));
}

/// 289A934 and 316D440: from one point of the map to the next, as long as there are some.
#[test]
fn the_bell_goes_to_each_point_of_the_map_once() {
    let points = [at(4, 8), at(1, 8)];
    let mut b = field(&[], |run| {
        for (index, tile) in points.into_iter().enumerate() {
            let tile = run.stage.map.tile_mut(tile);
            tile.board.put("check_point_index", V::Number(index as f32));
        }
    });
    let id = enemy(&mut b, at(4, 7));
    let lead = node("enemy_spbell_s[pray]", "Act46SideRebuildNpcRoute", &[]).unwrap();
    let ends = node(
        "enemy_spbell_s[pray]",
        "CheckEnemyReachRouteEndPosition",
        &[],
    )
    .unwrap();
    for point in points {
        assert!(run(&mut b, id, &lead, &[]).0);
        assert_eq!(b.cursor(b.main_cursor(id)).data.end, point);
        assert!(!run(&mut b, id, &ends, &[]).0);
        b.set_position(id, (point.col as f32, point.row as f32));
        b.update_current_tile(id, true);
        assert!(run(&mut b, id, &ends, &[]).0);
    }
    let last = b.cursor(b.main_cursor(id)).data.end;
    assert!(!run(&mut b, id, &lead, &[]).0);
    assert_eq!(b.cursor(b.main_cursor(id)).data.end, last);
}

/// 2B8AC90: only an enemy that is moving can hang.
#[test]
fn an_enemy_hangs_while_it_has_nowhere_to_go() {
    let mut b = field(&[], |_| {});
    let id = enemy(&mut b, at(4, 7));
    frames(&mut b, 30);
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Move));
    let hangs = node("enemy_spbell_s[pray]", "CheckEnemyIsHanging", &[]).unwrap();
    assert!(!run(&mut b, id, &hangs, &[]).0);
    b.enemy_mut(id).hanging = true;
    assert!(run(&mut b, id, &hangs, &[]).0);
    b.knock_back(id, (0., -1.), 100., true);
    frames(&mut b, 1);
    b.enemy_mut(id).hanging = true;
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Unbalance));
    assert!(!run(&mut b, id, &hangs, &[]).0);
}
