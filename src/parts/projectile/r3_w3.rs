use crate::engine::{
    BattleController, BlackboardValue, Buff, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, ObjectPtr,
    edited_neighbours,
    projectile::{Launch, Origin},
    scheduler::MAIN,
};
use crate::entity::{Aim, MountKind};
use crate::stage::{AssetKind, prefab::shipped::Shipped};
use serde_json::json;

mod orbit;

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}

fn play_attack(b: &mut BattleController, owner: InstanceId, key: &str) -> Aim {
    let unit = b.unit_mut(owner);
    unit.clips = Shipped::clips(key);
    unit.playback = None;
    unit.mount_sample = None;
    b.play_at_speed(owner, "Attack", 1.).unwrap();
    b.tick_animation(owner, 0.);
    b.aim_at(owner, MountKind(2))
}

#[test]
fn tinman_caches_the_ability_owners_attack_and_only_grows_when_enabled() {
    let key = "projectile_chr_tinman_s1";
    let mut shipped = Shipped::open();
    let (b, owner, other) = edited_neighbours(|_| {});
    for (increase, expected) in [(false, 1.), (true, 2.)] {
        if increase {
            shipped.set(
                AssetKind::Projectile,
                key,
                ("CacheAtkToBBBehaviour", "_increaseByTime"),
                json!(1),
            );
        }
        let mut b = b.clone();
        let data = shipped.projectile(key).unwrap();
        let a = b.unit(owner).modes[0].attack.clone().unwrap();
        let original = b.ability(&a).board.clone();
        b.write(Some(&original), "atk_scale", BlackboardValue::Number(1.));
        b.write(Some(&original), "value", BlackboardValue::Number(2.));
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Unit(other, a),
                start: Aim::Fixed([3., 3., 0.]),
                target: Aim::Fixed([5., 3., 0.]),
            })
            .unwrap();
        let board = b.shot(id).payload.board.clone();
        let h = Some(&board);
        assert_eq!(b.fp(h, "cached_atk", 0.), b.unit(owner).atk());
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(b.board(h).number("atk_scale"), Some(expected));
        assert_eq!(b.board(Some(&original)).number("atk_scale"), Some(1.));
        b.stop_shot(id);
        assert_eq!(b.board(h).number("atk_scale"), Some(1.));
    }
}

#[test]
fn b3_sector_uses_the_source_unless_a_constant_direction_is_requested() {
    let key = "projectile_enemy_murad";
    let mut shipped = Shipped::open();
    let (b, owner, _) = edited_neighbours(|_| {});
    for fixed in [false, true] {
        if fixed {
            shipped.set(
                AssetKind::Projectile,
                key,
                ("SectorFarthestPointMovement", "_useConstDirection"),
                json!(1),
            );
        }
        let mut b = b.clone();
        let data = shipped.projectile(key).unwrap();
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([3., 3., 0.]),
                target: Aim::Fixed([5., 3., 0.]),
            })
            .unwrap();
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(
            b.shot(id).position,
            if fixed { [3., 3.2, 0.] } else { [2.8, 3., 0.] }
        );
    }
}

#[test]
fn r4_a1_forcer_stops_tracking_only_when_the_enemy_is_balanced() {
    let data = Shipped::open()
        .projectile("projectile_chr_forcer_s2")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&b);
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
            start: b.aim_at(owner, MountKind::HIT),
            target: b.aim_at(target, MountKind::HIT),
        })
        .unwrap();
    let mut pushed = b.clone();
    pushed.knock_back(target, (1., 0.), 450., true);
    assert_eq!(
        pushed.enemy(target).state(),
        Some(crate::engine::EnemyState::Unbalance)
    );
    for (battle, kept) in [(&mut b, false), (&mut pushed, true)] {
        let uid = battle.instance_uid(shot);
        battle.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
        assert_eq!(battle.instance_uid(shot) == uid, kept);
    }
}

#[test]
fn amiya_draws_for_each_half_and_only_s2_reaches_before_timeout_stop() {
    use crate::entity::card::ShotPair;
    use crate::trace::Event;
    let shipped = Shipped::open();
    let (mut b, owner, _) = edited_neighbours(|run| {
        for key in ["projectile_amiya", "projectile_amiya_s2"] {
            let pair = ShotPair {
                logic: format!("{key}_logic"),
                graphic: format!("{key}_graphic"),
                muzzle: MountKind(2),
                skin_logic: false,
            };
            for k in [&pair.logic, &pair.graphic] {
                run.shots.insert(k.clone(), shipped.projectile(k).unwrap());
            }
            run.squad[0].replacements.insert(key.into(), pair);
        }
    });
    b.face_to(owner, (1., 0.), true, false);
    let start = play_attack(&mut b, owner, "enemy_2037_sygirl");
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    for (key, draws, distance) in [("projectile_amiya", 2, 2.5), ("projectile_amiya_s2", 3, 2.)] {
        let mut b = b.clone();
        let mut rng = b.random_imp().clone();
        let (x, y) = rng.vector2((1., 1.));
        let len = (x * x + y * y).sqrt();
        // C1_Attack, socket 2 at t=0: a Z rotation, scale .27, then the camera tilt.
        let (z, w) = (f32::from_bits(0xbe209649), f32::from_bits(0x3f7cd51a));
        let norm = (z * z + w * w).sqrt();
        let (z, w) = (z / norm, w / norm);
        let (x, y) = (x / len * distance, y / len * distance);
        let dx = ((x - 2. * z * z * x) - 2. * w * z * y) * 0.27;
        let dy = ((y + 2. * w * z * x) - 2. * z * z * y) * 0.27;
        let dy = dy - 2. * 0.25881913_f32 * 0.25881913 * dy;
        let imp = b.random_imp().drawn;
        let trivial = b.random_trivial().drawn;
        let id = b
            .launch(Launch {
                data: &shipped.projectile(key).unwrap(),
                from: Origin::Ability(attack.clone()),
                start,
                target: Aim::Fixed([10., 4., 0.]),
            })
            .unwrap();
        let uid = b.instance_uid(id);
        assert_eq!(b.random_imp().drawn - imp, draws);
        assert_eq!(b.random_trivial().drawn - trivial, draws);
        assert!(!b.shot(id).adjustable);
        let [a, d, z] = b.shot_world_position(id);
        assert_eq!(z, 0.);
        b.on_tick(|_, _| {});
        let t = (FIXED_DELTA_TIME_FP / Fp::from_float(0.15)).as_float();
        let t = Fp::from_float(1. - (-10. * t).exp2()).as_float();
        let (sx, sy) = b.stage().map.anchor();
        assert_eq!(
            b.shot(id).position,
            [a + ((a + dx) - a) * t - sx, d + ((d + dy) - d) * t - sy, 0.]
        );
        for _ in 1..8 {
            b.on_tick(|_, _| {});
        }
        assert_eq!(b.instance_uid(id), uid);
        b.on_tick(|_, _| {});
        assert_eq!(b.instance_uid(id), 0);
        assert!(b.trace().unwrap().iter().any(|r| matches!(r.event, Event::ProjStop { uid: shot, reached, .. } if shot == uid && reached == u8::from(draws == 3))));
    }
}

#[test]
fn the_first_tween_can_start_the_reused_shot_tracking_early() {
    let data = Shipped::open()
        .projectile("projectile_amiya_logic")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let start = play_attack(&mut b, owner, "enemy_2037_sygirl");
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let fire = |b: &mut BattleController| {
        b.launch(Launch {
            data: &data,
            from: Origin::Ability(attack.clone()),
            start,
            target: Aim::Fixed([10., 4., 0.]),
        })
        .unwrap()
    };
    let id = fire(&mut b);
    b.on_tick(|_, _| {});
    let mut control = b.clone();
    b.stop_shot(id);
    let next = fire(&mut b);
    let other = fire(&mut control);
    assert_eq!(b.shot(next).host, b.shot(id).host);
    for _ in 0..3 {
        b.on_tick(|_, _| {});
        control.on_tick(|_, _| {});
    }
    assert_eq!(b.shot(next).position, control.shot(other).position);
    b.on_tick(|_, _| {});
    control.on_tick(|_, _| {});
    assert_ne!(b.shot(next).position, control.shot(other).position);
}

#[test]
fn bombd_refuses_a_second_fall_on_the_return_trip() {
    let mut shipped = Shipped::open();
    let key = "projectile_bombd";
    shipped.set(
        AssetKind::Projectile,
        key,
        ("BombdMovement", "_comeBack"),
        json!(1),
    );
    let err = shipped.projectile(key).unwrap_err().to_string();
    assert!(
        err.starts_with("shipped: projectile_bombd BombdMovement[")
            && err.contains("]._comeBack: a second fall on return is not supported"),
        "{err}"
    );
}

#[test]
fn bombd_falls_for_whole_ticks_then_starts_tracing() {
    let mut shipped = Shipped::open();
    let key = "projectile_bombd";
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let start = play_attack(&mut b, owner, "enemy_1040_bombd");
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let dir = b.mount_direction(&start, [0., -1., 0.]).unwrap().unwrap();
    let len = (dir[2] * dir[2] + (dir[0] * dir[0] + dir[1] * dir[1])).sqrt();
    for (bits, steps) in [(None, 9), (Some("3c23d70a"), 1), (Some("00000000"), 0)] {
        if let Some(bits) = bits {
            shipped.set(
                AssetKind::Projectile,
                key,
                ("BombdMovement", "_fallingTime"),
                json!(bits),
            );
        }
        let mut b = b.clone();
        let id = b
            .launch(Launch {
                data: &shipped.projectile(key).unwrap(),
                from: Origin::Ability(attack.clone()),
                start,
                target: Aim::Fixed([10., 4., 0.]),
            })
            .unwrap();
        let mut point = b.shot(id).position;
        let dt = FIXED_DELTA_TIME_FP;
        for _ in 0..steps {
            b.common_tick_shot(id, dt);
            point = [0, 1, 2]
                .map(|i| crate::math::round4(point[i] + dir[i] / len * (dt.as_float() * 0.7)));
            assert_eq!(b.shot(id).position, point);
        }
        b.common_tick_shot(id, dt);
        assert!(b.shot(id).position[0] > point[0] + 0.1);
    }
    shipped.set(
        AssetKind::Projectile,
        key,
        ("BombdMovement", "_moveType"),
        json!(7),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_moveType")
    );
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
fn a1_snsant_delta_force_only_pulls_the_tagged_mount() {
    let data = Shipped::open().projectile("projectile_snsant_s1").unwrap();
    let (mut b, owner, _) = edited_neighbours(|run| {
        run.templates.entry("empty".into()).or_default();
    });
    let target = enemy(&b);
    b.release_from_blocker(target);
    b.set_position(target, (2., 3.));
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    let weak = -3 - b.force_level(owner, target, 0);
    b.write(Some(&board), "force", BlackboardValue::Number(weak as f32));
    b.write(Some(&board), "delta_force", BlackboardValue::Number(1.));
    for (tag, pulled) in [("infection", true), ("other", false)] {
        let mut b = b.clone();
        b.enemy_mut(target).tags = [tag.to_owned()].into();
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed(b.root_position(target)),
                target: b.aim_at(target, MountKind::HIT),
            })
            .unwrap();
        b.reach(id);
        b.on_tick(|_, _| {});
        b.on_tick(|_, _| {});
        assert_eq!(b.is_pulled(target), pulled);
    }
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
fn x39_chen3_turns_after_moving_and_clears_only_the_already_hit_list() {
    use crate::stage::GridPosition;
    let mut shipped = Shipped::open();
    let key = "projectile_chr_chen3_s3";
    let data = shipped.projectile(key).unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&b);
    b.set_direction(owner, 1);
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let id = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: Aim::Fixed([2.2, 2., 0.]),
            target: Aim::Fixed([6., 2., 0.]),
        })
        .unwrap();
    assert!(b.hit_with(id, target, false));
    assert!(!b.hit_with(id, target, false));
    let next = GridPosition { row: 2, col: 3 };
    let draws = b.random_imp().drawn;
    for (high, kinds, turns) in [
        (true, 1, true),
        (false, 1, false),
        (false, 1 | (1 << 3), true),
        (false, 1 | (1 << 2), true),
    ] {
        let mut b = b.clone();
        b.tile_mut(next).highland = high;
        b.tile_mut(next).kinds = kinds;
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(b.shot(id).position, [2.25, 2., 0.]);
        assert_eq!(b.shot(id).count, 1);
        assert_eq!(b.hit_with(id, target, false), turns);
        b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        assert_eq!(
            b.shot(id).position,
            if turns {
                [2.25, 1.95, 0.]
            } else {
                [2.3, 2., 0.]
            }
        );
        assert_eq!(b.random_imp().drawn, draws);
    }
    let mut ring = b.clone();
    for (row, col) in [(2, 3), (1, 2), (2, 1), (3, 2)] {
        ring.tile_mut(GridPosition { row, col }).highland = true;
    }
    for (ticks, at) in [
        (1, [2.25, 2., 0.]),
        (6, [2.2, 1.75, 0.]),
        (10, [1.75, 1.8, 0.]),
        (10, [1.8, 2.25, 0.]),
    ] {
        for _ in 0..ticks {
            ring.common_tick_shot(id, FIXED_DELTA_TIME_FP);
        }
        assert_eq!(ring.shot(id).position, at);
    }
    let mut close = b.clone();
    close.tile_mut(next).highland = true;
    close.shot_mut(id).position[0] = 2.44;
    close.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert_eq!(close.shot(id).position[0], 2.49);
    assert!(close.was_hit(id, target), "within _hitEps");
    b.shot_mut(id).position[0] = b.stage().map.width as f32 - 0.8;
    b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
    assert!(!b.was_hit(id, target), "map edge");
    shipped.set(
        AssetKind::Projectile,
        key,
        ("ChangeStateWithHighlandBehaviour", "_checkHitHighland"),
        json!(2),
    );
    let err = shipped.projectile(key).unwrap_err().to_string();
    assert!(
        err.contains(key) && err.contains("_checkHitHighland"),
        "{err}"
    );
}

#[test]
fn a_root_body_turns_the_puddle_towards_the_source_direction() {
    let shipped = Shipped::open();
    let (mut base, owner, _) = edited_neighbours(|_| {});
    let target = enemy(&base);
    let attack = base.unit(owner).modes[0].attack.clone().unwrap();
    let board = base.ability(&attack).board.clone();
    base.write(
        Some(&board),
        "projectile_life_time",
        BlackboardValue::Number(5.),
    );
    for (key, range) in [
        ("projectile_chr_chen2_s2", "2-5"),
        ("projectile_chr_chen2_s3", "2-6"),
    ] {
        let data = shipped.projectile(key).unwrap();
        base.ability_mut(&attack).range.id = Some(range.into());
        for (dir, dx, dy) in [(1, 2., 0.), (2, 0., -2.), (3, -2., 0.), (0, 0., 2.)] {
            let mut b = base.clone();
            b.unit_mut(owner).direction = dir;
            b.set_position(target, (4. + dx, 3. + dy));
            let at = Aim::Fixed([4., 3., 0.]);
            let id = b
                .launch(Launch {
                    data: &data,
                    from: Origin::Ability(attack.clone()),
                    start: at,
                    target: at,
                })
                .unwrap();
            let start = b.trace().unwrap().len();
            b.reach(id);
            b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
            let uid = b.instance_uid(target);
            let hit = b.trace().unwrap()[start..].iter().any(|r| {
                matches!(r.event, crate::trace::Event::Impact { target, result: 1, .. } if target == uid)
            });
            assert!(hit, "{key} direction {dir}");
        }
    }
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
fn a4_martyr_scans_from_the_left_and_only_while_flying() {
    let mut shipped = Shipped::open();
    let key = "projectile_enemy_martyr_scan";
    let data = shipped.projectile(key).unwrap();
    assert!(
        !data
            .parts
            .iter()
            .any(|(name, _)| *name == "SelectorTrigger")
    );
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let target = enemy(&b);
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    b.write(
        Some(&board),
        "projectile_life_time",
        BlackboardValue::Number(5.),
    );
    let y = b.stage().map.height as f32 * 0.5 - 0.5;
    let at = Aim::Fixed([2., 1., 0.]);
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: at,
            target: at,
        })
        .unwrap();
    assert_eq!(b.shot(shot).position, [-0.5, y, 0.]);
    b.set_position(target, (2., y));
    for reached in [true, false] {
        let mut b = b.clone();
        b.shot_mut(shot).position = [2.4, y, 0.];
        b.shot_mut(shot).reached = reached;
        let index = data
            .parts
            .iter()
            .position(|(name, _)| *name == "SelectorForScanHitBehaviour")
            .unwrap();
        data.parts[index].1.tick(
            &mut b,
            crate::entity::PartRef {
                projectile: shot,
                index,
            },
            FIXED_DELTA_TIME_FP,
        );
        assert_eq!(b.was_hit(shot, target), !reached);
    }
    shipped.set(
        AssetKind::Projectile,
        key,
        ("SelectorForScanHitBehaviour", "_scanSelector"),
        json!([0, 8009823873481297506_i64]),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_scanSelector")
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
