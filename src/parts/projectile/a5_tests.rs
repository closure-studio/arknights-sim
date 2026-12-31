use crate::engine::{
    BattleController, BlackboardValue, Fp, InstanceId, ObjectPtr, edited_neighbours,
    projectile::{Launch, Origin},
};
use crate::entity::{AbilityRef, Aim, Attribute, MountKind};
use crate::stage::{AssetKind, prefab::shipped::Shipped};

fn field(board: &[(&str, f32)]) -> (BattleController, AbilityRef, InstanceId) {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.release_from_blocker(target);
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let own = b.ability(&attack).board.clone();
    for &(key, value) in board {
        b.write(Some(&own), key, BlackboardValue::Number(value));
    }
    (b, attack, target)
}

/// 2ED458C, 2ED492C: in the plane of the normal (0, 1, 2) a shot to the right has (0, -2, 1) / sqrt(5) at its side.
#[test]
fn orchd2_shots_fly_beside_their_target_until_it_is_lost() {
    let data = Shipped::open()
        .projectile("projectile_chr_orchd2_s1")
        .unwrap();
    let ahead = |board: &[(&str, f32)], lost: bool| {
        let (mut b, attack, target) = field(board);
        b.set_position(target, (5., 3.));
        let aim = b.aim_at(target, MountKind(0));
        let [x, y, z] = b.aim_point(&aim).unwrap().unwrap();
        let start = [x - 3., y, z];
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack),
                start: Aim::Fixed(start),
                target: aim,
            })
            .unwrap();
        if lost {
            b.set_position(target, (5., 1.));
            b.finish_me(target, crate::engine::Reason::Other);
        }
        // A sixteenth of a second at speed 15.
        b.common_tick_shot(shot, Fp::from_raw(1 << 28));
        let at = b.shot(shot).position;
        std::array::from_fn::<f32, 3, _>(|i| at[i] - start[i])
    };
    let near = |found: [f32; 3], wanted: [f32; 3]| {
        for i in 0..3 {
            assert!((found[i] - wanted[i]).abs() < 1e-3, "{found:?} {wanted:?}");
        }
    };
    near(ahead(&[], false), [0.9375, 0., 0.]);
    // sqrt(5) beside gives (3, -2, 1), which is sqrt(14) long.
    let offset = [("projectile_target_pos_offset", 5_f32.sqrt())];
    let beside = [0.751_67, -0.501_11, 0.250_56];
    near(ahead(&offset, false), beside);
    near(ahead(&offset, true), beside);
}

/// 2EA47D0: each quarter of a tile away from its source searches once, and the farthest distance ends the flight.
#[test]
fn orchd2_blade_searches_by_its_distance_and_not_by_time() {
    let key = "projectile_chr_orchd2_s3";
    let data = Shipped::open().projectile(key).unwrap();
    for (board, hits, left) in [
        (&[][..], [false, true], true),
        // The first search would come at three tiles.
        (&[("dist_interval", 3.)][..], [false, false], true),
        (&[("max_dist", 0.5)][..], [false, false], false),
    ] {
        let (mut b, attack, target) = field(board);
        let owner = b.ability_owner(&attack);
        // It flies where its source looks, to the right.
        b.unit_mut(owner).direction = 1;
        let [x, y, z] = b.root_position(owner);
        b.set_position(target, (x + 0.5, y));
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack),
                start: Aim::Fixed([x, y, z]),
                target: Aim::Fixed([x + 5., y, z]),
            })
            .unwrap();
        let ptr = ObjectPtr::new(&b, shot);
        for (step, hit) in hits.into_iter().enumerate() {
            // A sixty-fourth of a second at speed 10 stays below the quarter; the next one, longer, passes it.
            b.common_tick_shot(shot, Fp::from_raw(1 << (26 + 2 * step)));
            assert_eq!(b.was_hit(shot, target), hit, "{board:?} {step}");
        }
        assert_eq!(ptr.lock(&b).is_some_and(|id| !b.shot(id).stopped), left);
    }
}

/// 322387C, 3223A4C: both hits take the attack that the launch wrote on the board, 100 * 1 and 100 * 0.5, although she
/// has 300 by then. Without `_forceUseProjectileCachedAtk` they take the 300.
#[test]
fn orchd2_blade_hits_with_the_attack_of_its_launch() {
    let key = "projectile_chr_orchd2_s3";
    let mut own = Shipped::open();
    own.change(AssetKind::Projectile, key, |_, rows| {
        let lists = rows.iter_mut().flat_map(|row| row[2].as_array_mut());
        let lists = lists.flatten().filter_map(|field| field.get_mut(0));
        for text in lists.filter(|v| v.as_str().is_some_and(|s| s.contains("CachedAtk"))) {
            let own = text.as_str().unwrap();
            let forced = "\"_forceUseProjectileCachedAtk\":";
            let live = own.replace(&format!("{forced}true"), &format!("{forced}false"));
            assert_ne!(live, own);
            *text = live.into();
        }
    });
    let board = [
        ("atk_scale", 2.),
        ("atk_scale_magic", 1.),
        ("projectile_atk_scale", 0.5),
    ];
    for (shipped, damage) in [(Shipped::open(), 150.), (own, 450.)] {
        let data = shipped.projectile(key).unwrap();
        let (mut b, attack, target) = field(&board);
        let owner = b.ability_owner(&attack);
        b.unit_mut(owner).direction = 1;
        let [x, y, z] = b.root_position(owner);
        b.set_position(target, (x + 0.5, y));
        for (attribute, value) in [
            (Attribute::MaxHp, 1000),
            (Attribute::Def, 0),
            (Attribute::Res, 0),
        ] {
            b.overwrite_raw(target, attribute, Fp::from(value), true);
        }
        b.unit_mut(target).hp = Fp::from(1000);
        b.overwrite_raw(owner, Attribute::Atk, Fp::from(100), true);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack),
                start: Aim::Fixed([x, y, z]),
                target: Aim::Fixed([x + 5., y, z]),
            })
            .unwrap();
        b.overwrite_raw(owner, Attribute::Atk, Fp::from(300), true);
        for step in 0..2 {
            b.common_tick_shot(shot, Fp::from_raw(1 << (26 + 2 * step)));
        }
        assert!(b.was_hit(shot, target));
        assert_eq!(b.unit(target).hp.as_float(), 1000. - damage);
    }
}
