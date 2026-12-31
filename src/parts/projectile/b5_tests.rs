use crate::engine::{
    BlackboardValue, Fp, Shape, edited_neighbours,
    projectile::{Launch, Origin},
};
use crate::entity::{Aim, PartRef};
use crate::stage::{AssetKind, prefab::shipped::Shipped};

/// 2EAB110: only a text in `projectile_range` names the boxes of an AutoLoadBoxRange, here the 3x3 of `x-4`.
#[test]
fn a_named_projectile_range_loads_the_boxes_of_the_hit() {
    let data = Shipped::open()
        .projectile("projectile_enemy_shrknt_s")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.release_from_blocker(target);
    b.set_position(target, (2., 3.));
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    let named = || BlackboardValue::String("x-4".into());
    for (range, x, hit) in [
        (named(), 3., true),
        (named(), 5., false),
        (BlackboardValue::Number(3.), 3., false),
    ] {
        let mut b = b.clone();
        b.write(Some(&board), "projectile_range", range);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed([x, 3., 0.]),
                target: Aim::Fixed([x, 3., 0.]),
            })
            .unwrap();
        b.reach(shot);
        assert_eq!(b.was_hit(shot, target), hit, "{x}");
    }
}

/// 2EF39F8: once arrived, the shot goes on away from its source until `remaining_time` is over.
#[test]
fn thorn2_drifts_away_from_its_source_after_it_has_arrived() {
    let mut shipped = Shipped::open();
    shipped.drop(
        AssetKind::Projectile,
        "projectile_chr_thorn2_s2_logic",
        "ScalableAuraHitBehaviour",
    );
    let data = shipped
        .projectile("projectile_chr_thorn2_s2_logic")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    let [x, y, z] = b.tile_point(b.root_tile(owner).unwrap());
    for (key, value) in [
        ("projectile_move_speed", 3.),
        // Without it, it goes as soon as it is there (2ED1388).
        ("projectile_delay_time", 9.),
    ] {
        b.write(Some(&board), key, BlackboardValue::Number(value));
    }
    // A quarter second at speed 3 along (3, 4) / 5.
    for (time, steps) in [(0.6, 2.), (0.2, 0.), (0., 0.)] {
        let mut b = b.clone();
        b.write(
            Some(&board),
            "remaining_time",
            BlackboardValue::Number(time),
        );
        let target = [x - 3., y - 4., z];
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed(target),
                target: Aim::Fixed(target),
            })
            .unwrap();
        for _ in 0..5 {
            b.common_tick_shot(shot, Fp::from_raw(1 << 30));
        }
        let at = b.shot(shot).position;
        assert!(
            (at[0] - (target[0] - 0.45 * steps)).abs() < 1e-3,
            "{time} {at:?}"
        );
        assert!(
            (at[1] - (target[1] - 0.6 * steps)).abs() < 1e-3,
            "{time} {at:?}"
        );
    }
}

/// 2EBAD80: from its arrival on the circle grows by `projectile_range` * `value` each second, for `remaining_time`.
#[test]
fn thorn2_circle_grows_only_while_its_time_runs() {
    let mut shipped = Shipped::open();
    let data = shipped
        .projectile("projectile_chr_thorn2_s2_logic")
        .unwrap();
    shipped.set(
        AssetKind::Projectile,
        "projectile_chr_thorn2_s2_logic",
        ("ScalableAuraHitBehaviour", "_effectKey"),
        "".into(),
    );
    let hidden = shipped
        .projectile("projectile_chr_thorn2_s2_logic")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    for (key, value) in [
        ("projectile_range", 2.),
        ("value", 0.5),
        ("remaining_time", 0.6),
        ("projectile_delay_time", 9.),
    ] {
        b.write(Some(&board), key, BlackboardValue::Number(value));
    }
    // Two quarters of a second at 2 * 0.5 fit into 0.6 seconds.
    for (data, radius) in [(&data, 2.5), (&hidden, 2.)] {
        let mut b = b.clone();
        let at = Aim::Fixed([2., 3., 0.]);
        let shot = b
            .launch(Launch {
                data,
                from: Origin::Ability(attack.clone()),
                start: at,
                target: at,
            })
            .unwrap();
        for _ in 0..5 {
            b.common_tick_shot(shot, Fp::from_raw(1 << 30));
        }
        let is = |(name, _): &(&str, _)| *name == "ScalableAuraHitBehaviour";
        let index = data.parts.iter().position(is).unwrap();
        let projectile = shot;
        let shapes = data.parts[index]
            .1
            .colliders(&b, PartRef { projectile, index });
        assert_eq!(shapes.len(), 1);
        let Shape::Circle { radius: own, .. } = shapes[0] else {
            panic!("{shapes:?}");
        };
        assert_eq!(own, radius);
    }
}
