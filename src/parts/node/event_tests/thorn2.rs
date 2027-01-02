//! The extra projectile of char_1039_thorn2, which its module throws when it comes to the field.
use super::*;
use crate::engine::{Reason, Spawn, SpawnResult};
use crate::entity::Attribute::AttackSpeed;
use crate::parts::projectile::{extra::Tiles, polygon::corners};
use crate::stage::{GameData, GridPosition, Input, Member, Module, Run};

const THORN: u32 = 0x8000_0003;
const TEXAS: u32 = 0x8000_0004;
const HOME: GridPosition = GridPosition { row: 4, col: 5 };
/// On the road below it, which is no line of five tiles.
const ROAD: GridPosition = GridPosition { row: 1, col: 5 };

fn game(module: bool) -> Battle {
    squad(module, 0, &[(TEXAS, "char_102_texas")])
}
fn squad(module: bool, skill: i32, others: &[(u32, &str)]) -> Battle {
    let member = |card, character: &str, module, skill| Member {
        card,
        character: character.into(),
        phase: 2,
        level: 60,
        favor: 0,
        potential: 0,
        skill,
        skill_level: 7,
        skin: None,
        module,
    };
    let module = module.then(|| Module {
        id: "uniequip_003_thorn2".into(),
        level: 3,
    });
    let mut squad = vec![member(THORN, "char_1039_thorn2", module, skill)];
    squad.extend(others.iter().map(|&(card, key)| member(card, key, None, 0)));
    let input = Input {
        squad,
        ..Input::default()
    };
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.record_trace();
    b.start_game(run.into());
    b
}
fn put(b: &mut Battle, card: u32, at: GridPosition, direction: u8) -> InstanceId {
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let card = b
        .find_card(crate::engine::PlayerSide::Default, card)
        .unwrap();
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card, at, direction, how) else {
        panic!("nobody came to {at:?}");
    };
    id
}
fn wait(b: &mut Battle) {
    for _ in 0..60 {
        b.on_tick(|_, _| {});
    }
}
/// Both on the field, once whatever was thrown has arrived.
fn stand(module: bool, direction: u8) -> (Battle, InstanceId, InstanceId) {
    let mut b = game(module);
    let texas = put(&mut b, TEXAS, ROAD, 0);
    let thorn = put(&mut b, THORN, HOME, direction);
    wait(&mut b);
    (b, thorn, texas)
}
fn speed(b: &Battle, id: InstanceId) -> Fp {
    b.unit(id).get(AttackSpeed)
}
fn area(b: &Battle, id: InstanceId) -> (Option<GridPosition>, usize) {
    let tiles = Tiles::get(b, &Tiles::of(b, id).unwrap());
    (tiles.center, tiles.area.len())
}

/// 3-5 reaches two tiles ahead (3334944), and all that stand around the projectile there count as on a line.
#[test]
fn thorn2_throws_its_extra_projectile_ahead_and_covers_its_surroundings() {
    // Downwards it falls on row 2, whose surroundings hold ROAD.
    let (b, thorn, texas) = stand(true, 2);
    assert_eq!(area(&b, thorn), (Some(GridPosition { row: 2, col: 5 }), 9));
    assert_eq!(speed(&b, texas), Fp::from(120));
    // Upwards it falls on the last row, so three of the nine tiles are beside the map.
    let (b, thorn, texas) = stand(true, 0);
    assert_eq!(area(&b, thorn), (Some(GridPosition { row: 6, col: 5 }), 6));
    assert_eq!(speed(&b, texas), Fp::from(110));
    // Without the module there is none, and its talent gives half as much.
    let (b, thorn, texas) = stand(false, 2);
    assert_eq!(area(&b, thorn), (None, 0));
    assert_eq!(speed(&b, texas), Fp::from(105));
}

/// 29F08C4: it stops with its owner, and the next deployment throws another.
#[test]
fn thorn2_extra_projectile_stops_when_its_owner_leaves() {
    let (mut b, thorn, texas) = stand(true, 2);
    let shot = Tiles::live(&b, thorn).unwrap();
    // No time ends it (29F1364).
    for _ in 0..20 {
        wait(&mut b);
    }
    assert_eq!(Tiles::live(&b, thorn), Some(shot));
    let old = ObjectPtr::new(&b, shot);
    b.finish_me(thorn, Reason::Withdraw);
    wait(&mut b);
    assert_eq!(old.lock(&b), None);
    assert_eq!(speed(&b, texas), Fp::from(100));
    let again = put(&mut b, THORN, HOME, 0);
    wait(&mut b);
    assert!(Tiles::live(&b, again).is_some());
    assert_eq!(area(&b, again), (Some(GridPosition { row: 6, col: 5 }), 6));
}

/// RetireThorn2ExtraProjectile 32FB8F8.
#[test]
fn thorn2_retires_the_extra_projectile_of_the_buff_owner() {
    let list = load(json!([row(
        "thorn2_e_003_deploy",
        "RetireThorn2ExtraProjectile"
    )]))
    .unwrap();
    let (mut b, thorn, texas) = stand(true, 2);
    let mut s = b.snapshot();
    // Without a buff there is no owner to ask.
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    // Somebody without such a projectile changes nothing.
    s.buff = Some(attach(&mut b, texas, thorn));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(speed(&b, texas), Fp::from(120));
    let shot = Tiles::live(&b, thorn).unwrap();
    s.buff = Some(attach(&mut b, thorn, thorn));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.shot(shot).stopped);
    assert_eq!(Tiles::live(&b, thorn), None);
    assert_eq!(area(&b, thorn), (None, 0));
    wait(&mut b);
    assert_eq!(speed(&b, texas), Fp::from(110));
}

/// _RefreshExtraTileEffects 3079D00, of the aura of the allies alone. In the corner of the map four tiles are left:
/// it draws the first of them, then one of the two beside it, and after that there is no choice.
#[test]
fn thorn2_draws_the_order_of_the_tiles_around_its_extra_projectile() {
    for (module, expected) in [(true, [0, 2]), (false, [0, 0])] {
        let mut b = game(module);
        let thorn = put(&mut b, THORN, GridPosition { row: 4, col: 8 }, 0);
        wait(&mut b);
        let corner = GridPosition { row: 6, col: 8 };
        let reached = if module { (Some(corner), 4) } else { (None, 0) };
        assert_eq!(area(&b, thorn), reached);
        let own = b.unit(thorn).attached.clone();
        let shared = own.into_iter().filter(|a| {
            let class = format!("{:?}", b.ability(a).class);
            class.starts_with("Shared")
        });
        let shared: Vec<_> = shared.collect();
        let mut found = shared.iter().map(|a| {
            b.detach_ability(a);
            let before = b.random_trivial().drawn;
            b.attach_ability(a, thorn, false);
            b.random_trivial().drawn - before
        });
        let mut found = [found.next().unwrap(), found.next().unwrap()];
        found.sort_unstable();
        assert_eq!(found, expected);
    }
}

/// AssignFarthestForwardTileInAnchorRangeToBB 3334944 from another ally, as char_1055_phenxi uses it.
#[test]
fn phenxi_looks_ahead_from_the_stored_ally_or_the_latest_one() {
    let list = node(
        "phenxi_echo_buff",
        "AssignFarthestForwardTileInAnchorRangeToBB",
        "_useCachedAnchor",
    );
    let mut b = game(false);
    let thorn = put(&mut b, THORN, HOME, 2);
    let board = b.boards.insert(Blackboard::default());
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, thorn, thorn));
    // Nobody else is there.
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    let texas = put(&mut b, TEXAS, ROAD, 0);
    let mut found = |b: &mut Battle| {
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        ["row", "col"].map(|key| b.board(Some(&board)).number(key).unwrap())
    };
    // 1-1 reaches one tile ahead, up or to the right.
    assert_eq!(found(&mut b), [2., 5.]);
    b.unit_mut(texas).direction = 1;
    assert_eq!(found(&mut b), [1., 6.]);
    // The owner itself never serves as the stored one (315D97C).
    let uid = b.instance_uid(thorn);
    b.write(Some(&board), "anchor_uid_key", V::Number(uid as f32));
    assert_eq!(found(&mut b), [1., 6.]);
}

const GRAVEL: u32 = 0x8000_0012;
const FENCE: [(u32, &str, GridPosition); 3] = [
    // They block two, one and three.
    (TEXAS, "char_102_texas", ROAD),
    (GRAVEL, "char_237_gravel", GridPosition { row: 3, col: 3 }),
    (
        0x8000_0013,
        "char_136_hsguma",
        GridPosition { row: 3, col: 7 },
    ),
];
/// The third skill as it begins, with the projectile that it has thrown.
fn fence(module: bool) -> (Battle, InstanceId, InstanceId) {
    let mut b = squad(module, 2, &FENCE.map(|(card, key, _)| (card, key)));
    for (card, _, at) in FENCE {
        put(&mut b, card, at, 3);
    }
    wait(&mut b);
    let thorn = put(&mut b, THORN, HOME, 2);
    wait(&mut b);
    b.change_own_sp(thorn, Fp::from(100), true);
    assert!(b.cast_skill(thorn, true));
    for _ in 0..90 {
        let shots = b.shots().into_iter().filter_map(|shot| shot.lock(&b));
        let mut shots = shots.filter(|&id| corners(&b, id).is_some());
        if let Some(shot) = shots.next() {
            return (b, thorn, shot);
        }
        b.on_tick(|_, _| {});
    }
    panic!("nothing was thrown")
}
fn arrive(b: &mut Battle, shot: InstanceId) {
    while !b.shot(shot).reached {
        assert!(!b.shot(shot).stopped);
        b.on_tick(|_, _| {});
    }
}
fn grid(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}

/// PolygonProjectileToTile 3152150, with the selector of its skill: of four in reach the three that block least
/// (2B0A744), of two that block one the newest first. The module adds the tile of the extra projectile (29F2288).
#[test]
fn thorn2_fences_the_tiles_of_those_that_block_least() {
    let cast = [HOME, grid(3, 3), ROAD];
    let (b, _, shot) = fence(false);
    assert_eq!(corners(&b, shot).unwrap(), cast);
    let (b, thorn, shot) = fence(true);
    let extra = area(&b, thorn).0.unwrap();
    assert_eq!(extra, grid(0, 5));
    assert_eq!(corners(&b, shot).unwrap(), [&cast[..], &[extra]].concat());
}

/// Thorn2PolygonRange: the fence lies between (3, 3), (5, 4) and (5, 1), 0.325 further out.
#[test]
fn thorn2_fence_finds_whom_its_outline_meets() {
    let (mut b, _, shot) = fence(false);
    let enemy = moving_enemy(&mut b);
    arrive(&mut b, shot);
    b.on_tick(|_, _| {});
    let mut found = |at| {
        b.set_position(enemy, at);
        crate::parts::projectile::polygon::found(&mut b, shot).contains(&enemy)
    };
    assert!(found((4.5, 2.5)));
    // The box ends at 4.29. At column 4 the upper edge is at 3.86, and the circle of the enemy (0.1) reaches it from
    // 3.97 on.
    assert!(found((4., 3.95)));
    assert!(!found((4., 4.)));
    assert!(!found((7., 3.)));
}

/// 2EBF0EC: outside of the outline it still hits whom an ally in it blocks.
#[test]
fn thorn2_fence_hits_whom_its_allies_block() {
    let (mut b, _, shot) = fence(false);
    let enemy = moving_enemy(&mut b);
    arrive(&mut b, shot);
    let gravel = b.operators().map(|(id, _)| id);
    let gravel = gravel
        .into_iter()
        .find(|&id| b.grid(id) == grid(3, 3))
        .unwrap();
    b.set_position(enemy, (2., 3.));
    for (blocks, hurt) in [(vec![enemy], true), (vec![], false)] {
        let mut b = b.clone();
        b.hold(gravel, &blocks);
        let before = b.unit(enemy).hp;
        let me = crate::parts::projectile::polygon::hits(&b, shot);
        let part = b.shot(shot).parts[me.index].class.clone();
        // It hits each second.
        part.tick(&mut b, me, Fp::from(1));
        assert_eq!(b.unit(enemy).hp < before, hurt);
    }
}

/// ProjectileBBIncreaseByTimeBehaviour: -0.8 % each second from -13 % to -25 %, only after it has arrived.
#[test]
fn thorn2_fence_weakens_more_with_time() {
    let (mut b, _, shot) = fence(false);
    let atk = |b: &Battle| {
        let board = b.board(Some(&b.shot(shot).payload.board));
        board.number("atk").unwrap()
    };
    assert_eq!(atk(&b), -0.13);
    arrive(&mut b, shot);
    let mut seen = vec![];
    for tick in 0..500 {
        let now = atk(&b);
        if seen.last().is_none_or(|&(_, last)| last != now) {
            seen.push((tick, now));
        }
        b.on_tick(|_, _| {});
    }
    let steps: Vec<_> = seen.windows(2).map(|two| two[1].0 - two[0].0).collect();
    // The first one comes with the arrival, so the fifteenth is there after fourteen seconds.
    assert_eq!(steps, [30; 14]);
    assert_eq!(seen[0], (0, -0.138));
    assert_eq!(seen[14], (420, -0.25));
}

/// 29F08C4: a retired extra projectile goes on until the fence that it holds is gone (29F28E0).
#[test]
fn thorn2_extra_projectile_stays_for_its_fence() {
    let list = load(json!([row(
        "thorn2_e_003_deploy",
        "RetireThorn2ExtraProjectile"
    )]))
    .unwrap();
    let (mut b, thorn, shot) = fence(true);
    let extra = Tiles::live(&b, thorn).unwrap();
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, thorn, thorn));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(area(&b, thorn), (None, 0));
    wait(&mut b);
    assert!(!b.shot(extra).stopped);
    b.stop_shot(shot);
    assert!(b.shot(extra).stopped);
}
