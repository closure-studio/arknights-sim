use crate::engine::{
    BattleController, BlackboardValue, Buff, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, ObjectPtr,
    edited_neighbours,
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
fn rope_attaches_before_pulling_and_a_stun_interrupts_the_wait() {
    let mut shipped = Shipped::open();
    let key = "projectile_rope_s1_logic";
    let data = shipped.projectile(key).unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&b);
    b.release_from_blocker(target);
    b.set_position(target, (2., 3.));
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    b.write(Some(&board), "force", BlackboardValue::Number(2.));
    let id = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: Aim::Fixed(b.root_position(target)),
            target: Aim::Unit(ObjectPtr::new(&b, target)),
        })
        .unwrap();
    b.reach(id);
    assert!(super::class::Link::own(&b, id).attached);
    assert!(!b.is_pulled(target));
    b.on_tick(|_, _| {});
    assert!(!b.is_pulled(target));
    let mut interrupted = b.clone();
    interrupted
        .add_buff(
            owner,
            Some(owner),
            Buff {
                key: "stun".into(),
                flags: vec![Flag::Stunned],
                modifiers: vec![],
                lifetime: None,
            },
        )
        .unwrap()
        .unwrap();
    interrupted.on_tick(|_, _| {});
    assert!(!interrupted.is_pulled(target));
    assert!(ObjectPtr::new(&b, id).lock(&interrupted).is_none());
    b.on_tick(|_, _| {});
    assert!(b.is_pulled(target));
    b.stop_shot(id);
    assert!(!b.is_pulled(target));
    for (field, value) in [("_splitDamage", 1), ("_maxHitTimes", 2)] {
        shipped.set(
            AssetKind::Projectile,
            key,
            ("HarpoonProjectile", field),
            json!(value),
        );
    }
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_splitDamage")
    );
}

#[test]
fn chen2_force_bypasses_the_count_limit_only_on_a_due_tick() {
    let mut shipped = Shipped::open();
    let key = "projectile_chr_chen2_s2";
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&b);
    b.set_position(target, b.ability_position(owner));
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    b.ability_mut(&attack).range.id = Some("0-1".into());
    let board = b.ability(&attack).board.clone();
    b.write(
        Some(&board),
        "projectile_life_time",
        BlackboardValue::Number(5.),
    );
    for force in [true, false] {
        if !force {
            shipped.set(
                AssetKind::Projectile,
                key,
                ("SelectorForceHitBehaviour", "_forceHit"),
                json!(0),
            );
        }
        let data = shipped.projectile(key).unwrap();
        let mut b = b.clone();
        let at = Aim::Fixed(b.root_position(owner));
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: at,
                target: at,
            })
            .unwrap();
        b.reach(id);
        assert_eq!(b.shot(id).count, 0);
        b.shot_mut(id).limit = 0;
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        let count = b.shot(id).count;
        assert_eq!(count > 0, force);
        b.shot_mut(id).limit = 5;
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(b.shot(id).count, count);
        b.common_tick_shot(id, Fp::from(1));
        assert!(b.shot(id).count > count);
    }
    shipped.set(
        AssetKind::Projectile,
        key,
        ("SelectorForceHitBehaviour", "_selector"),
        json!([0, 0]),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_selector")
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
