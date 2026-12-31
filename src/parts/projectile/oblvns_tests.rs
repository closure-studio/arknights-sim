//! The shots of char_4182_oblvns: a wave, and a controller that seeks, traces and slides on.
use crate::engine::{
    BattleController, BlackboardValue, Fp, InstanceId, ObjectPtr, edited_neighbours,
    projectile::{Launch, Origin},
};
use crate::entity::Aim;
use crate::stage::{AssetKind::Projectile, prefab::shipped::Shipped};
use serde_json::json;

const START: [f32; 3] = [1., 3., 0.];

/// Its shot flies to the right from (1, 3), and an enemy stands `ahead` of that point.
fn fly(
    own: &Shipped,
    key: &str,
    ahead: f32,
    draws: usize,
    board: &[(&str, f32)],
) -> (BattleController, InstanceId, InstanceId) {
    let data = own.projectile(key).unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.release_from_blocker(target);
    for _ in 0..draws {
        b.random_imp().next();
    }
    b.set_position(target, (START[0] + ahead, START[1]));
    b.unit_mut(owner).direction = 1;
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let given = b.ability(&attack).board.clone();
    for &(key, value) in board {
        b.write(Some(&given), key, BlackboardValue::Number(value));
    }
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: Aim::Fixed(START),
            target: Aim::Fixed([START[0] + 5., START[1], 0.]),
        })
        .unwrap();
    (b, shot, target)
}
fn float(value: f32) -> serde_json::Value {
    json!(format!("{:08x}", value.to_bits()))
}

/// 2EE1128, 2EDFA5C at 0.8 tiles per second and half the height: 0.8 ahead has sin(0.8) / 2 at its side, and 6.4 is
/// the second turn, which is twice as high. An even number is a sine, and an odd one its other side.
#[test]
fn oblvns_shot_waves_about_its_direction() {
    let own = Shipped::open();
    let near = |found: f32, wanted: f32| assert!((found - wanted).abs() < 1e-4, "{found} {wanted}");
    let mut sides = Vec::new();
    for draws in 0..12 {
        let (mut b, shot, _) = fly(&own, "projectile_chr_oblvns_s3_phy", 7.9, draws, &[]);
        for step in 1..=64 {
            b.common_tick_shot(shot, Fp::from_raw(1 << 29));
            let [x, y, _] = b.shot(shot).position;
            if step == 8 {
                near(x, 1.8);
                near((y - 3.).abs(), 0.358_678);
                sides.push(y > 3.);
            }
            if step == 64 {
                near(x, 7.4);
                near((y - 3.).abs(), 0.116_549);
                assert_eq!(y > 3., *sides.last().unwrap());
            }
        }
    }
    assert!(sides.contains(&true) && sides.contains(&false));
    // The movement without a function stays on the line.
    let (mut b, shot, _) = fly(&own, "projectile_chr_oblvns", 7.9, 0, &[]);
    for _ in 0..8 {
        b.common_tick_shot(shot, Fp::from_raw(1 << 29));
    }
    near(b.shot(shot).position[0], 3.);
    near(b.shot(shot).position[1], 3.);
}

/// 2EE9634, 2EE98BC: it looks at once and then each 0.4 seconds, but traces nobody in the first 0.1 seconds. Seven
/// sixteenths of a second are the first beyond 0.4.
#[test]
fn oblvns_shot_traces_after_its_first_seconds_by_its_timer() {
    let key = "projectile_chr_oblvns";
    let class = "MovementSwitchControllerOblvns";
    for (field, traced) in [
        (None, 7),
        (Some(("_tickTime", 0.1)), 2),
        (Some(("_switchToTracingTime", 0.)), 1),
    ] {
        let mut own = Shipped::open();
        if let Some((name, value)) = field {
            own.set(Projectile, key, (class, name), float(value));
        }
        let (mut b, shot, target) = fly(&own, key, 0.95, 0, &[]);
        for step in 1..=7 {
            assert_eq!(b.shot_target(shot), (step > traced).then_some(target));
            b.common_tick_shot(shot, Fp::from_raw(1 << 28));
        }
        assert_eq!(b.shot_target(shot), Some(target), "{field:?}");
    }
}

/// 2EE9C18, 2EEA280: past its target it flies on for `passby_delay`, or a second. Thirty truncated thirtieths are not
/// more than one second, and fifteen not more than half of one. Without `_traceThoughAndHitPassby` it never slides.
#[test]
fn oblvns_shot_slides_on_past_its_target() {
    let key = "projectile_chr_oblvns_s2";
    let class = "MovementSwitchControllerOblvns";
    for (board, through, slides) in [
        (&[][..], true, Some(31)),
        (&[("passby_delay", 0.5)][..], true, Some(16)),
        (&[], false, None),
    ] {
        let mut own = Shipped::open();
        own.drop(Projectile, key, "SelectorHitBehaviour");
        let passes = json!(i32::from(through));
        own.set(Projectile, key, (class, "_traceThoughAndHitPassby"), passes);
        let (mut b, shot, target) = fly(&own, key, 1.5, 0, board);
        let ptr = ObjectPtr::new(&b, shot);
        let (mut reached, mut beyond) = (None, 0.);
        let mut frame = 0;
        while ptr.lock(&b).is_some() && frame < 150 {
            b.set_position(target, (START[0] + 1.5, START[1]));
            b.on_tick(|_, _| {});
            frame += 1;
            if let Some(id) = ptr.lock(&b).filter(|&id| b.shot(id).reached) {
                reached.get_or_insert(frame);
                beyond = b.shot(id).position[0];
            }
        }
        let reached = reached.unwrap();
        match slides {
            // The state changes in the frame after it arrived.
            Some(frames) => {
                assert_eq!(frame - reached, frames + 1, "{board:?}");
                assert!(beyond > START[0] + 2.5, "{beyond}");
            }
            None => assert_eq!(frame, 150),
        }
    }
}
