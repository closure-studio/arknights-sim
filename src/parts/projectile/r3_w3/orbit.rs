use super::*;
use crate::engine::projectile::Touch;
use crate::entity::PartRef;

fn orbit(key: &str, values: &[(&str, f32)]) -> (BattleController, InstanceId, InstanceId) {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&a).board.clone();
    for &(k, value) in values {
        b.write(Some(&board), k, BlackboardValue::Number(value));
    }
    let [x, y, z] = b.tile_point(b.grid(owner));
    let data = Shipped::open().projectile(key).unwrap();
    let id = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(a),
            start: Aim::Fixed([x, y + 1., z]),
            target: b.aim_at(owner, MountKind(0)),
        })
        .unwrap();
    (b, owner, id)
}

#[test]
fn hsgma2_only_slows_while_the_aura_has_a_valid_target() {
    let (mut b, _, id) = orbit("projectile_chr_hsgma2_s2", &[]);
    let aura = PartRef {
        projectile: id,
        index: 2,
    };
    let part = b.shot(id).parts[aura.index].class.clone();
    let target = enemy(&b);
    let mut slowed = b.clone();
    part.touch(&mut slowed, aura, Touch::Enter(target));
    for _ in 0..121 {
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        slowed.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    }
    assert!(!b.shot(id).stopped);
    b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert!(b.shot(id).stopped);
    slowed.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert!(!slowed.shot(id).stopped);
    part.touch(&mut slowed, aura, Touch::Exit(target));
    for _ in 0..100 {
        slowed.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    }
    assert!(slowed.shot(id).stopped);
}

/// 2E98CE4 takes one that leaves out of validTargets before the handler (2E98D3C) counts its colliders, or drops
/// it because its object goes back to the pool.
#[test]
fn hsgma2_goes_on_as_soon_as_its_target_is_recycled() {
    use crate::parts::projectile::aura::AuraHit;
    let (mut b, _, id) = orbit("projectile_chr_hsgma2_s2", &[]);
    let aura = PartRef {
        projectile: id,
        index: 2,
    };
    let part = b.shot(id).parts[aura.index].class.clone();
    let target = enemy(&b);
    let mut two = b.clone();
    for touch in [Touch::Enter(target), Touch::Enter(target)] {
        part.touch(&mut two, aura, touch);
        assert!(AuraHit::occupied(&two, aura));
    }
    part.touch(&mut two, aura, Touch::Exit(target));
    assert!(!AuraHit::occupied(&two, aura));

    for _ in 0..5 {
        let [x, y, _] = b.shot(id).position;
        b.set_position(target, (x, y));
        b.on_tick(|_, _| {});
    }
    assert!(AuraHit::occupied(&b, aura));
    // One that is dead is within until then.
    b.unit_mut(target).hp = Fp::from(0);
    assert!(AuraHit::occupied(&b, aura));
    b.recycle_unit(target);
    assert!(!AuraHit::occupied(&b, aura));
}

#[test]
fn x68_cetsyr_moves_one_degree_without_arriving_and_stops_before_turning_when_dead() {
    let (b, owner, id) = orbit("projectile_chr_cetsyr_talent", &[("dynamic_spd", 30.)]);
    let [x, y, z] = b.tile_point(b.grid(owner));
    let start = [x, y + 1., z];
    assert_eq!(b.shot(id).position, start);
    for dead in [false, true] {
        let mut b = b.clone();
        if dead {
            b.unit_mut(owner).hp = Fp::from(0);
        }
        let draws = b.random_imp().drawn;
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(b.shot(id).stopped, dead);
        assert!(!b.shot(id).reached);
        assert_eq!(
            b.shot(id).position,
            if dead {
                start
            } else {
                [x - 0.017452406, y + 0.9998477, z]
            }
        );
        assert_eq!(b.random_imp().drawn, draws);
    }
}

#[test]
fn x68_radius_moves_by_one_hundredth_even_at_zero_speed() {
    let (mut b, owner, id) = orbit(
        "projectile_chr_cetsyr_talent_s2",
        &[
            ("dynamic_spd", 0.),
            ("default_radius", 1.),
            ("final_radius", 1.015),
        ],
    );
    let [x, y, _] = b.tile_point(b.grid(owner));
    for radius in [1.01, 1.015, 1.015] {
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(b.shot(id).position, [x, y + radius, 0.]);
    }
}

#[test]
fn x68_only_a_moving_orbit_follows_the_center_before_rotating() {
    let (mut b, owner, id) = orbit("projectile_enemy_tersia_s1", &[("dynamic_spd", 0.)]);
    b.character_mut(owner).tile.col += 1;
    let [x, y, z] = b.root_position(owner);
    b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert_eq!(b.shot(id).position, [x, y + 0.8, z]);

    let (mut b, owner, id) = orbit("projectile_enemy_lrtsia_p2_2", &[("dynamic_spd", 30.)]);
    let [x, y, z] = b.tile_point(b.grid(owner));
    b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert_eq!(b.shot(id).position, [x + 0.017452406, y + 0.9998477, z]);
}

#[test]
fn x68_moving_orbit_reads_back_both_the_projected_and_the_rotated_point() {
    // 2EF1CB4–2EF1D84: center (5, 3), anchor (-4, -3), radius 0.8.
    for (speed, ticks, expected) in [
        (150., 12, (0x4089d46a, 0x4059999c)),
        (90., 15, (0x408de5e8, 0x40643432)),
    ] {
        let (mut b, _, id) = orbit("projectile_enemy_tersia_s1", &[("dynamic_spd", speed)]);
        for _ in 0..ticks {
            b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        }
        let [x, y, _] = b.shot(id).position;
        assert_eq!((x.to_bits(), y.to_bits()), expected, "speed {speed}");
    }
}

#[test]
fn x69_cetsyr_reopens_for_stay_only_after_the_first_tick_above_the_period() {
    for (board, ticks) in [(&[][..], 62), (&[("cooldown", 1.)][..], 32)] {
        let (mut b, owner, id) = orbit("projectile_chr_cetsyr_talent_s2", board);
        let a = enemy(&b);
        let route = b.cursor(b.main_cursor(a)).route.clone();
        let other = b
            .spawn_with_route(MAIN, "enemy_1000_gopro_2", route, &Default::default())
            .unwrap();
        let me = PartRef {
            projectile: id,
            index: 1,
        };
        let part = b.shot(id).parts[me.index].class.clone();
        assert!(b.add_move_scale(id, Fp::from_float(0.5)));
        let mut queued = b.clone();
        part.touch(&mut queued, me, Touch::Enter(owner));
        part.touch(&mut queued, me, Touch::Enter(a));
        queued.on_tick(|_, _| {});
        assert_eq!(queued.shot(id).count, 1);
        assert!(queued.was_hit(id, a));
        part.touched(&mut b, me, Touch::Enter(a));
        assert_eq!(b.shot(id).count, 1);
        part.touched(&mut b, me, Touch::Enter(other));
        assert_eq!(b.shot(id).count, 1);
        for _ in 1..ticks {
            b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        }
        part.touched(&mut b, me, Touch::Stay(other));
        assert_eq!(b.shot(id).count, 1);
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        part.touched(&mut b, me, Touch::Stay(other));
        assert_eq!(b.shot(id).count, 2);
    }
}

#[test]
fn x68_x69_reject_unsupported_orbit_and_hit_options_at_load() {
    let key = "projectile_chr_cetsyr_talent";
    for (class, field, value) in [
        ("RotateAroundMovement", "_stopIfTargetDead", 0),
        ("CoolDownAfterHitBehaviour", "_exceptTraceTarget", 1),
    ] {
        let mut shipped = Shipped::open();
        shipped.set(AssetKind::Projectile, key, (class, field), json!(value));
        let why = shipped.projectile(key).unwrap_err().to_string();
        assert!(
            why.contains(key)
                && why.contains(class)
                && why.contains(field)
                && why.contains("require"),
            "{why}"
        );
    }
}
