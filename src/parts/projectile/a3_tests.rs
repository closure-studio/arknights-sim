//! The parts of the projectiles of char_1015_aglna2.
use crate::engine::{
    BattleController, BattleError, BlackboardValue, Fp, InstanceId, PlayerSide, Spawn, SpawnResult,
    edited_neighbours,
    projectile::{Launch, Origin},
};
use crate::entity::{Aim, MountKind, ProjectileData};
use crate::stage::prefab::shipped::{LEVEL_INPUTS, Shipped, silence};
use crate::stage::{AssetKind, GameData, GridPosition, Input, Member, Run};
use serde_json::{Value, json};
use std::sync::Arc;

const WAVE: &str = "projectile_chr_aglna2_s2_fly";
const FLIGHT: &str = "projectile_chr_aglna2_s3_fly";
const AURA: &str = "projectile_chr_aglna2_s3_aura";
const DT: Fp = Fp::from_raw(143165576);

fn shipped(key: &str, changes: &[((&str, &str), Value)]) -> Arc<ProjectileData> {
    let mut own = Shipped::open();
    silence(&mut own, key);
    if key == WAVE {
        // Its box also turns to the camera, which is not modelled.
        let flat = ("AdvancedMovement", "_freezeRotationXY");
        own.set(AssetKind::Projectile, key, flat, json!(1));
    }
    for (field, value) in changes {
        own.set(AssetKind::Projectile, key, *field, value.clone());
    }
    own.projectile(key).unwrap()
}
/// From where its owner stands.
fn launch(b: &mut BattleController, owner: InstanceId, data: &Arc<ProjectileData>) -> InstanceId {
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let start = Aim::Fixed(b.tile_point(b.root_tile(owner).unwrap()));
    b.launch(Launch {
        data,
        from: Origin::Ability(attack),
        start,
        target: start,
    })
    .unwrap()
}
fn write(b: &mut BattleController, owner: InstanceId, key: &str, value: f32) {
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    b.write(Some(&board), key, BlackboardValue::Number(value));
}
/// How far it has come when it is there, unless it is not after five seconds.
fn arrives(b: &mut BattleController, shot: InstanceId) -> Option<f32> {
    let [x, y, _] = b.shot(shot).position;
    for _ in 0..150 {
        b.common_tick_shot(shot, DT);
        if b.shot(shot).reached {
            let [to, row, _] = b.shot(shot).position;
            assert!((row - y).abs() < 1e-3, "it leaves its row");
            return Some((to - x).abs());
        }
    }
    None
}

/// 2EB6344: `max_dist` of the board takes the place of the four tiles of the component, and none of zero counts.
#[test]
fn a_wave_arrives_after_the_distance_of_its_board() {
    let only = |on: i32| {
        shipped(
            WAVE,
            &[(("ProjectileReachConditionBehaviour", "_reachOn"), json!(on))],
        )
    };
    let (asks, ignores) = (only(1), only(0));
    let (b, owner, _) = edited_neighbours(|_| {});
    let come = |data, far: Option<f32>| {
        let mut b = b.clone();
        if let Some(far) = far {
            write(&mut b, owner, "max_dist", far);
        }
        let shot = launch(&mut b, owner, data);
        arrives(&mut b, shot)
    };
    for (far, least) in [(Some(1.), 1.), (Some(2.), 2.), (None, 4.)] {
        let there = come(&asks, far).unwrap();
        assert!(
            there > least - 1e-3 && there < least + 0.5,
            "{far:?} {there}"
        );
    }
    // Its movement has no target, so nothing else counts as its arrival (2ED1BA4).
    assert_eq!(come(&asks, Some(0.)), None);
    assert_eq!(come(&ignores, Some(1.)), None);
}

/// 2EB64E4: the tile where it was born does not count until it has left it once.
#[test]
fn a_wave_arrives_on_the_next_highland_but_not_where_it_starts() {
    let on = ("ProjectileReachConditionBehaviour", "_reachOn");
    let first = ("ProjectileReachConditionBehaviour", "_ignoreInitialTile");
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let own = b.root_tile(owner).unwrap();
    for at in b.all_tiles().collect::<Vec<_>>() {
        b.tile_mut(at).highland = at == own || (at.col - own.col).abs() == 2;
    }
    for (ignores, from, to) in [(1, 1.5, 2.), (0, 0., 0.3)] {
        let data = shipped(WAVE, &[(on, json!(2)), (first, json!(ignores))]);
        let mut b = b.clone();
        let shot = launch(&mut b, owner, &data);
        let there = arrives(&mut b, shot).unwrap();
        assert!((from..to).contains(&there), "{ignores} {there}");
    }
}

fn place(b: &mut BattleController, card: u32, at: GridPosition) -> InstanceId {
    let c = b.find_card(PlayerSide::Default, card).unwrap();
    let spawn = Spawn {
        free: true,
        ..Default::default()
    };
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(c, at, 3, spawn) else {
        panic!("{at:?}")
    };
    (0..60).for_each(|_| b.on_tick(|_, _| {}));
    id
}
/// 2EC7028: it needs its source in a skill, or whoever has come back with the same card (2EC69DC).
#[test]
fn an_aura_stops_with_the_skill_of_its_source() {
    let data = GameData::open("data".as_ref()).unwrap();
    let card = 0x8000_0001;
    let input = Input {
        squad: vec![Member {
            card,
            character: "char_201_moeshd".into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        ..Default::default()
    };
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let id = place(&mut b, card, GridPosition { row: 3, col: 5 });
    let aura = shipped(AURA, &[]);
    let runs = |b: &mut BattleController, id: InstanceId, on: bool| {
        b.skill_mut(id).state.locked_progress = on.then_some(Fp::from(1));
    };
    let lives = |b: &mut BattleController, shot: InstanceId| {
        b.common_tick_shot(shot, DT);
        !b.shot(shot).stopped
    };
    let shot = launch(&mut b, id, &aura);
    assert!(!lives(&mut b, shot));
    runs(&mut b, id, true);
    let shot = launch(&mut b, id, &aura);
    assert!(lives(&mut b, shot));
    let mut other = b.clone();
    runs(&mut other, id, false);
    assert!(!lives(&mut other, shot));
    let there = GridPosition { row: 3, col: 3 };
    let done = b.move_like_respawn(id, there, 1, false, false);
    let SpawnResult::Succeeded(Some(id)) = done else {
        panic!("no respawn")
    };
    let mut other = b.clone();
    assert!(!lives(&mut other, shot));
    runs(&mut b, id, true);
    assert!(lives(&mut b, shot));
}

/// 2EE4C5C, 2EE4F24: without a tile that the ability finds it flies to the tile of the shared board, which can change
/// under way, or else to that of its source, writes where it arrives and stops one frame later.
#[test]
fn a_flight_goes_to_the_tile_of_the_shared_board() {
    let faces = ("SourceGraphicFollowBehaviour", "_faceToMoveDirection");
    let data = shipped(FLIGHT, &[(faces, json!(0))]);
    let (b, owner, _) = edited_neighbours(|_| {});
    let own = b.root_tile(owner).unwrap();
    let tile = |col| GridPosition { row: 1, col };
    let set = |b: &mut BattleController, at: GridPosition| {
        for (key, value) in [("row", at.row), ("col", at.col)] {
            b.shared_data(owner)
                .put(key, BlackboardValue::Number(value as f32));
        }
    };
    for (first, then, end) in [
        (None, None, own),
        (Some(tile(3)), None, tile(3)),
        (Some(tile(3)), Some(tile(6)), tile(6)),
    ] {
        let mut b = b.clone();
        if let Some(at) = first {
            set(&mut b, at);
        }
        let shot = launch(&mut b, owner, &data);
        let uid = b.instance_uid(shot);
        for frame in 0..600 {
            if b.instance_uid(shot) != uid {
                break;
            }
            if let Some(at) = then.filter(|_| frame == 5) {
                assert!(!b.shot(shot).reached);
                set(&mut b, at);
            }
            b.on_tick(|_, _| {});
        }
        assert_ne!(b.instance_uid(shot), uid, "{end:?}: still there");
        let board = b.shared_data(owner);
        let there = ["aglna2_target_row", "aglna2_target_col"].map(|key| board.int(key));
        assert_eq!(there, [Some(end.row), Some(end.col)]);
    }
}

/// 2BD275C: her mount points are where the wave is, so nobody else may aim at one of them, and she may not start a
/// shot, until it is over.
#[test]
fn a_wave_that_carries_its_source_refuses_who_needs_a_mount_point_of_it() {
    let (b, owner, other) = edited_neighbours(|_| {});
    let (wave, bolt) = (shipped(WAVE, &[]), shipped("projectile_crossbow", &[]));
    let shoot = |b: &mut BattleController, from: InstanceId, at: InstanceId| {
        let attack = b.unit(from).modes[0].attack.clone().unwrap();
        let shot = b.launch(Launch {
            data: &bolt,
            from: Origin::Ability(attack),
            start: Aim::Fixed([0.; 3]),
            target: b.aim_at(at, MountKind::HIT),
        });
        assert_eq!(b.shot_target(shot.unwrap()), Some(at));
    };
    for (before, from, at, refused) in [
        (false, other, owner, true),
        (true, other, owner, true),
        (false, other, other, false),
        (false, owner, other, true),
        (true, owner, other, false),
    ] {
        for stops in [false, true] {
            let mut b = b.clone();
            if before {
                shoot(&mut b, from, at);
            }
            let flight = launch(&mut b, owner, &wave);
            if !before {
                shoot(&mut b, from, at);
            }
            assert!(b.game().unwrap().checked_result().is_ok());
            if stops {
                b.stop_shot(flight);
            } else {
                b.common_tick_shot(flight, DT);
            }
            let case = (before, from == owner, at == owner, stops);
            match b.game().unwrap().checked_result() {
                Err(BattleError::Mode(error)) => {
                    assert!(refused, "{case:?}");
                    assert_eq!(error.uid, b.instance_uid(owner));
                    let text = error.reason().to_string();
                    assert!(text.contains("mount points that follow"), "{text}");
                }
                result => assert!(result.is_ok() && !refused, "{case:?}"),
            }
        }
    }
}
