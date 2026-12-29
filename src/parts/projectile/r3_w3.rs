use crate::engine::{
    BattleController, BlackboardValue, InstanceId, ObjectPtr, edited_neighbours,
    projectile::{Launch, Origin},
    scheduler::MAIN,
};
use crate::entity::Aim;
use crate::stage::{AssetKind, prefab::shipped::Shipped};
use serde_json::json;

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}

#[test]
fn dkmage_resets_the_chain_range_even_when_the_parent_ignores_scale() {
    let mut shipped = Shipped::open();
    let key = "projectile_enemy_dkmage";
    let data = shipped.projectile(key).unwrap();
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let first = enemy(&b);
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let next = b
        .spawn_with_route(MAIN, "enemy_1000_gopro_2", route, &Default::default())
        .unwrap();
    b.set_position(first, (2., 1.));
    b.set_position(next, (3.4, 1.));
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    for (name, value) in [("max_target", 2.), ("projectile_range", 1.6)] {
        b.write(Some(&board), name, BlackboardValue::Number(value));
    }
    for (scale, hits) in [(1., true), (0.5, false)] {
        let mut b = b.clone();
        b.write(Some(&board), "range_scale", BlackboardValue::Number(scale));
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed(b.root_position(first)),
                target: Aim::Unit(ObjectPtr::new(&b, first)),
            })
            .unwrap();
        b.reach(shot);
        assert!(b.was_hit(shot, first));
        assert_eq!(b.was_hit(shot, next), hits);
    }
    shipped.set(
        AssetKind::Projectile,
        key,
        ("ChainLightningHitBehaviour", "_rangeToLoad"),
        json!([0, 123]),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_rangeToLoad")
    );
}

#[test]
fn dwlock_uses_the_selector_not_its_never_trigger() {
    let mut shipped = Shipped::open();
    let key = "projectile_enemy_dwlock_charge";
    let data = shipped.projectile(key).unwrap();
    let (b, _, owner) = edited_neighbours(|_| {});
    let target = enemy(&b);
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    for (distance, hits) in [(0., true), (4., false)] {
        let mut b = b.clone();
        b.set_position(target, (2. + distance, 1.));
        let at = Aim::Fixed([2., 1., 0.]);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: at,
                target: at,
            })
            .unwrap();
        b.reach(shot);
        assert_eq!(b.was_hit(shot, target), hits);
    }
    shipped.set(
        AssetKind::Projectile,
        key,
        ("SelectorHitBehaviour", "_selector"),
        json!([0, -3984605541764493100_i64]),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_selector")
    );
}
