use crate::engine::projectile::{Launch, Origin, Touch};
use crate::engine::{
    BattleController, BlackboardValue, FIXED_DELTA_TIME_FP, Fp, InstanceId, edited_neighbours,
};
use crate::entity::{Aim, PartRef};
use crate::stage::{AssetKind, GridPosition, prefab::shipped::Shipped};
use serde_json::json;

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}
fn launch(
    b: &mut BattleController,
    shipped: &Shipped,
    key: &str,
    owner: InstanceId,
    from: [f32; 3],
    to: [f32; 3],
) -> InstanceId {
    b.launch(Launch {
        data: &shipped.projectile(key).unwrap(),
        from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
        start: Aim::Fixed(from),
        target: Aim::Fixed(to),
    })
    .unwrap()
}
/// How many steps it takes until it is gone.
fn steps(b: &mut BattleController, id: InstanceId) -> usize {
    let ended = |b: &BattleController| b.instance_uid(id) == 0;
    (1..200)
        .find(|_| {
            b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
            ended(b)
        })
        .expect("it ends")
}

/// 8 tiles a second are 4/15 a step. Two tiles take 8 steps, and every search that finds somebody adds one more,
/// up to the 5 of the prefab (19 steps) or what the board says (3: 12 steps).
#[test]
fn b4_yato_flies_on_for_each_target_up_to_the_limit() {
    let shipped = Shipped::open();
    let (b, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&b);
    let at = b.root_position(owner);
    for (alive, most, count) in [(false, None, 8), (true, None, 19), (true, Some(3.), 12)] {
        let mut b = b.clone();
        b.set_position(target, (at[0] + 1., at[1]));
        if !alive {
            b.unit_mut(target).hp = Fp::from(0);
        }
        if let Some(most) = most {
            let a = b.unit(owner).modes[0].attack.clone().unwrap();
            let board = b.ability(&a).board.clone();
            b.write(Some(&board), "max_dist", BlackboardValue::Number(most));
        }
        let to = [at[0] + 9., at[1], at[2]];
        let id = launch(
            &mut b,
            &shipped,
            "projectile_chr_yato2_s3_logic",
            owner,
            at,
            to,
        );
        assert_eq!(steps(&mut b, id), count, "{alive} {most:?}");
        // Found from 0.5333, 0.8, 1.0667, 1.3333 and 1.6 (0.51 and its body), and hit anew each time.
        assert_eq!(b.shot(id).count, if alive { 5 } else { 0 });
    }
}

/// Half a tile a step to a target 2.2 away, one second ahead at one tile a second, and back at a quarter of 15.
#[test]
fn b4_narant_s2_hits_only_after_it_has_flown_past_its_target() {
    let shipped = Shipped::open();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&b);
    let at = b.root_position(owner);
    let to = [at[0] + 2.2, at[1], at[2]];
    let key = "projectile_chr_narant_s2_logic";
    let id = launch(&mut b, &shipped, key, owner, at, to);
    let index = b.shot(id).data.parts.iter();
    let index = index
        .clone()
        .position(|(name, _)| *name == "NarantS2HitBehaviour");
    let me = PartRef {
        projectile: id,
        index: index.unwrap(),
    };
    let stay = |b: &mut BattleController| {
        let class = b.shot(id).parts[me.index].class.clone();
        class.touched(b, me, Touch::Stay(target));
        b.shot(id).count
    };
    let x = |b: &BattleController| b.shot(id).position[0] - at[0];
    for step in 1..=5 {
        assert!(!b.shot(id).reached, "{step}");
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    }
    assert!(b.shot(id).reached && (x(&b) - 2.2).abs() < 1e-3);
    for _ in 0..29 {
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    }
    assert!((x(&b) - 2.2 - 29. / 30.).abs() < 2e-3);
    assert_eq!(stay(&mut b), 0);
    b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    let far = x(&b);
    assert!((far - 3.2).abs() < 2e-3);
    assert_eq!(stay(&mut b), 1);
    b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert!((far - x(&b) - 0.125).abs() < 1e-3);
    // 3.075 are left: 24 steps come to 0.075, which is within 0.1.
    assert_eq!(steps(&mut b, id), 24);
}

/// It arrives in the third step, waits 0.01 s and comes back at a quarter of its speed. Without the way back it ends.
#[test]
fn b4_narant_s3_returns_after_its_delay_only_if_it_comes_back() {
    let mut shipped = Shipped::open();
    let key = "projectile_chr_narant_s3_logic";
    for back in [true, false] {
        shipped.set(
            AssetKind::Projectile,
            key,
            ("NarantS3Movement", "_comeBack"),
            json!(i32::from(back)),
        );
        let (mut b, owner, _) = edited_neighbours(|_| {});
        let at = b.root_position(owner);
        let to = [at[0] + 1.2, at[1], at[2]];
        let id = launch(&mut b, &shipped, key, owner, at, to);
        let own = crate::engine::ObjectPtr::new(&b, id);
        let x = |b: &BattleController| b.shot(id).position[0] - at[0];
        for to in [0.5, 1.] {
            b.on_tick(|_, _| {});
            assert!(!b.shot(id).reached && (x(&b) - to).abs() < 1e-3);
        }
        // The wait of 0.01 s is over at the end of the same frame.
        b.on_tick(|_, _| {});
        assert_eq!(own.lock(&b).is_some(), back);
        if back {
            assert!(b.shot(id).reached && (x(&b) - 1.2).abs() < 1e-3);
            b.on_tick(|_, _| {});
            assert!((x(&b) - 1.075).abs() < 1e-3);
        }
    }
}

/// From 2.2 the first step comes to 2.2667, which is 0.2333 from the next tile and within the 0.4 of the prefab.
/// From 2 it is still 0.4333 away.
#[test]
fn b4_clemnt_stops_only_close_to_a_tile_that_is_closed() {
    let shipped = Shipped::open();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    b.set_direction(owner, 1);
    let next = GridPosition { row: 2, col: 3 };
    let here = GridPosition { row: 2, col: 2 };
    b.tile_mut(next).highland = false;
    b.tile_mut(next).passable = 3;
    let close: [fn(&mut BattleController, GridPosition, GridPosition); 4] = [
        |_, _, _| {},
        |b, _, next| b.tile_mut(next).passable = 2,
        |b, _, next| b.tile_mut(next).highland = true,
        |b, here, _| b.tile_mut(here).goes[0] &= !(1 << 1),
    ];
    for (i, close) in close.into_iter().enumerate() {
        for x in [2.2, 2.] {
            let mut b = b.clone();
            close(&mut b, here, next);
            let id = launch(
                &mut b,
                &shipped,
                "projectile_chr_clemnt_s2_lr",
                owner,
                [x, 2., 0.],
                [6., 2., 0.],
            );
            b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
            assert_eq!(b.instance_uid(id) == 0, i > 0 && x > 2.1, "{i} {x}");
        }
    }
}
