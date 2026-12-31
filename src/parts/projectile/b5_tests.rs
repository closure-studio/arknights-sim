use crate::engine::{
    BlackboardValue, edited_neighbours,
    projectile::{Launch, Origin},
};
use crate::entity::Aim;
use crate::stage::prefab::shipped::Shipped;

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
