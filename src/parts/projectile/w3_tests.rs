use crate::engine::{
    Blackboard, BlackboardValue, FIXED_DELTA_TIME_FP, Fp, ObjectPtr, RangeOptions,
    edited_neighbours,
    projectile::{Launch, Origin},
    scheduler::MAIN,
};
use crate::entity::{Aim, Assignment, Family};
use crate::stage::{AssetKind, prefab::shipped::Shipped};
use serde_json::json;

#[test]
fn a5_custom_hit_count_uses_the_shipped_limit_not_infinity() {
    let mut shipped = Shipped::open();
    let (b, owner, _) = edited_neighbours(|_| {});
    for key in [
        "projectile_chr_bdhkgt_s2_logic",
        "projectile_chr_christ_s2_logic",
    ] {
        let limit = |shipped: &Shipped| {
            let mut b = b.clone();
            let shot = b
                .launch(Launch {
                    data: &shipped.projectile(key).unwrap(),
                    from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
                    start: Aim::Fixed([1., 1., 0.]),
                    target: Aim::Fixed([4., 1., 0.]),
                })
                .unwrap();
            b.shot(shot).limit
        };
        assert_eq!(limit(&shipped), 512);
        let field = ("SimpleProjectile", "_hitNumType");
        shipped.set(AssetKind::Projectile, key, field, json!(2));
        assert_eq!(limit(&shipped), 128);
    }
}

#[test]
fn dmage_arrives_after_the_step_and_its_first_hit_keeps_the_link() {
    let mut shipped = Shipped::open();
    let key = "projectile_dmage";
    let data = shipped.projectile(key).unwrap();
    let (b, owner, target) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[b.unit(owner).mode]
        .attack
        .clone()
        .unwrap();
    for (distance, reaches) in [(0.38, true), (0.48, false)] {
        let mut b = b.clone();
        let [x, y, z] = b.root_position(target);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed([x - distance, y, z]),
                target: Aim::Unit(ObjectPtr::new(&b, target)),
            })
            .unwrap();
        assert!(!b.shot(shot).adjustable);
        b.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
        assert_eq!(b.shot(shot).reached, reaches);
        assert_eq!(b.shot(shot).count, i32::from(reaches));
        assert!(!b.shot(shot).stopped);
    }
    shipped.set(
        AssetKind::Projectile,
        key,
        ("HarpoonMovement", "_extendToLenth"),
        json!(1),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_extendToLenth")
    );
}

#[test]
fn visual_body_offsets_and_sprite_rotation_leave_the_flight_alone() {
    let mut shipped = Shipped::open();
    let (b, owner, _) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[b.unit(owner).mode]
        .attack
        .clone()
        .unwrap();
    let fly = |shipped: &Shipped, key: &str| {
        let data = shipped.projectile(key).unwrap();
        let mut b = b.clone();
        let mut random = b.random_imp().clone();
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed([0.; 3]),
                target: Aim::Fixed([5., 0., 0.]),
            })
            .unwrap();
        b.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
        assert_eq!(b.random_imp().next(), random.next());
        assert!(b.shot(shot).position[0] > 0.);
        (b.shot(shot).position, b.shot(shot).parts.len())
    };
    let key = "projectile_chr_acdrop_s2";
    let before = fly(&shipped, key);
    let class = "AdvancedMovementWithRandomBodyOffset";
    shipped.set(
        AssetKind::Projectile,
        key,
        (class, "_randomRange"),
        json!(["00000000", "00000000", "00000000"]),
    );
    assert_eq!(fly(&shipped, key), before);
    shipped.set(AssetKind::Projectile, key, (class, "_moveType"), json!(2));
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_moveType")
    );
    let key = "projectile_yuki_dart";
    let before = fly(&shipped, key);
    shipped.drop(AssetKind::Projectile, key, "TweenRotate");
    assert_eq!(fly(&shipped, key), before);
}

#[test]
fn turdus_chain_budget_and_hit_scales_follow_separate_marks() {
    let shipped = Shipped::open();
    let data = shipped.projectile("projectile_chr_turdus").unwrap();
    let heal = shipped
        .ability(AssetKind::Character, "char_4224_turdus", "RangedHeal")
        .unwrap();
    let (mut b, first, next) = edited_neighbours(|_| {});
    let a = b.make_abilities(first, &heal.specs).pop().unwrap();
    let mut board = Blackboard::default();
    for (key, value) in [
        ("chain.atk_scale", 0.5),
        ("chain.atk_scale_2", 2.),
        ("heal_scale", 0.25),
    ] {
        board.put(key, BlackboardValue::Number(value));
    }
    b.give_ability(
        &a,
        first,
        &Assignment {
            family: Family::General,
            signal: None,
            board: board.into(),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    let run = |limit: f32, mark: Option<(_, &str)>| {
        let mut b = b.clone();
        let board = b.ability(&a).board.clone();
        b.write(
            Some(&board),
            "chain.max_target",
            BlackboardValue::Number(limit),
        );
        for id in [first, next] {
            b.unit_mut(id).hp = Fp::from(1);
        }
        if let Some((id, key)) = mark {
            b.add_buff(
                id,
                Some(first),
                crate::engine::Buff {
                    key: key.into(),
                    flags: vec![],
                    modifiers: vec![],
                    lifetime: None,
                },
            )
            .unwrap()
            .unwrap();
        }
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed(b.root_position(first)),
                target: Aim::Unit(ObjectPtr::new(&b, first)),
            })
            .unwrap();
        b.reach(shot);
        assert!(b.was_hit(shot, first));
        b.unit(next).hp - Fp::from(1)
    };
    let base = run(2., None);
    assert!(base > Fp::default());
    assert_eq!(run(1., None), Fp::default());
    assert_eq!(
        run(1., Some((first, "turdus[free_jump]"))),
        base * Fp::from(2)
    );
    assert_eq!(run(2., Some((next, "turdus[free_jump]"))), base);
    assert_eq!(
        run(2., Some((next, "turdus[atk_scale_up]"))),
        base * Fp::from(2)
    );
}

#[test]
fn leizi_reaches_once_and_scales_each_hit_before_damage() {
    let mut shipped = Shipped::open();
    let key = "projectile_leizi";
    let attack = shipped
        .ability(AssetKind::Character, "char_306_leizi", "RangedAttack")
        .unwrap();
    let (mut b, _, owner) = edited_neighbours(|run| {
        // Leizi's active buff sluggish uses this template.
        run.templates.entry("empty".into()).or_default();
    });
    let first = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let next = b
        .spawn_with_route(MAIN, "enemy_1000_gopro_2", route, &Default::default())
        .unwrap();
    b.set_position(first, (2., 1.));
    b.set_position(next, (3., 1.));
    b.unit_mut(owner).searches = attack.searches.into();
    b.set_up_searches(owner);
    let a = b.make_abilities(owner, &attack.specs).pop().unwrap();
    let mut board = Blackboard::default();
    let prefix = &b.ability(&a).meta.prefix;
    board.put(&format!("{prefix}max_target"), BlackboardValue::Number(2.));
    b.give_ability(
        &a,
        owner,
        &Assignment {
            family: Family::General,
            signal: None,
            board: board.into(),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    let hit = |shipped: &Shipped, rate: Option<f32>| {
        let data = shipped.projectile(key).unwrap();
        let mut b = b.clone();
        if let Some(rate) = rate {
            let board = b.ability(&a).board.clone();
            b.write(
                Some(&board),
                "chain.atk_scale",
                BlackboardValue::Number(rate),
            );
        }
        let at = b.root_position(first);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed(at),
                target: Aim::Unit(ObjectPtr::new(&b, first)),
            })
            .unwrap();
        let hp = b.unit(next).hp;
        b.reach(shot);
        b.reach(shot);
        assert_eq!(b.shot(shot).count, 2);
        assert!(b.was_hit(shot, first) && b.was_hit(shot, next));
        assert_eq!(
            b.hit_state(&b.damage_node(&a).unwrap()).scale,
            Fp::from_float(rate.unwrap_or(0.85))
        );
        (hp - b.unit(next).hp, b.shot(shot).parts.len())
    };
    let (loss, parts) = hit(&shipped, None);
    assert!(loss > Fp::default() && hit(&shipped, Some(1.)).0 > loss);
    shipped.drop(AssetKind::Projectile, key, "ChainLightningEffectBehaviour");
    assert_eq!(hit(&shipped, None), (loss, parts - 1));
    shipped.set(
        AssetKind::Projectile,
        key,
        ("ChainLightningHitBehaviour", "_selectTargetOnce"),
        json!(1),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_selectTargetOnce")
    );
}

#[test]
fn roland_token_relay_flies_to_alive_token_before_real_target() {
    let shipped = Shipped::open();
    let key = "projectile_chr_roland";
    let data = shipped.projectile(key).unwrap();
    let (base, owner, other) = edited_neighbours(|_| {});
    let attack = base.unit(owner).modes[base.unit(owner).mode]
        .attack
        .clone()
        .unwrap();
    let real_target = [8., 1., 0.];
    // Counterexample: without an alive token, flies straight toward real_target.
    let mut direct = base.clone();
    let shot_direct = direct
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack.clone()),
            start: Aim::Fixed([0., 0., 0.]),
            target: Aim::Fixed(real_target),
        })
        .unwrap();
    direct.common_tick_shot(shot_direct, FIXED_DELTA_TIME_FP);
    let direct_pos = direct.shot(shot_direct).position;
    assert!(direct_pos[0] > 0.2 && direct_pos[2].abs() < 1e-4);

    // With an alive token linked to owner (token.linked == owner.card_uid), flies to token first.
    let mut relayed = base.clone();
    let r = std::sync::Arc::make_mut(&mut relayed.running_game().run);
    r.squad[1].linked = r.squad[0].member.card;
    r.squad[0].linked = r.squad[1].member.card;
    r.squad[1].token = Some(crate::entity::card::TokenData {
        no_tile_buff: false,
        policy: crate::entity::card::Policy::Default,
        side: crate::entity::BattleSide::Ally,
        infinite: false,
        recharge_once: false,
        hidden: false,
        ignore_excluded: false,
        initial: 1,
        rally: false,
        category: 1,
        rewrite: false,
        rewrite_all: false,
        height_only: false,
        height_by_self: false,
        allow_block: false,
        sync_sp: false,
        resource: false,
        trap: false,
        filter_tags: vec![],
        offset: crate::stage::GridPosition { row: 0, col: 0 },
    });
    let tok_pos = relayed.root_position(other);
    let tok_tile_z = relayed.tile_point(relayed.root_tile(other).unwrap())[2];
    let enemy = relayed.enemies().next().unwrap().0;
    let enemy_pos = relayed.root_position(enemy);
    let shot = relayed
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: Aim::Fixed([tok_pos[0] - 0.05, tok_pos[1], tok_tile_z - 0.6]),
            target: Aim::Unit(ObjectPtr::new(&relayed, enemy)),
        })
        .unwrap();
    // Starts within 0.1 of token relay point: first tick snaps to token and switches to real target without finishing.
    relayed.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
    assert!(!relayed.shot(shot).reached);
    assert!(!relayed.shot(shot).stopped);
    assert!((relayed.shot(shot).position[2] - (tok_tile_z - 0.6)).abs() < 1e-4);
    // Next tick moves toward the real enemy target.
    let before = relayed.shot(shot).position;
    let dist = |p: [f32; 3]| {
        let [dx, dy, dz] = [
            p[0] - enemy_pos[0],
            p[1] - enemy_pos[1],
            p[2] - enemy_pos[2],
        ];
        (dx * dx + dy * dy + dz * dz).sqrt()
    };
    relayed.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
    assert!(dist(relayed.shot(shot).position) < dist(before) - 0.1);
}

#[test]
fn snsant_net_catcher_aims_at_first_pull_destination_and_stops_when_no_hit() {
    let shipped = Shipped::open();
    let key = "projectile_snsant_s2";
    let data = shipped.projectile(key).unwrap();
    let (base, owner, _) = edited_neighbours(|_| {});
    let attack = base.unit(owner).modes[base.unit(owner).mode]
        .attack
        .clone()
        .unwrap();
    let enemy = base.enemies().next().unwrap().0;
    let [ex, ey, _] = base.root_position(enemy);
    let dest = (ex + 5., ey);
    // Reaches firstPullBackDestination (ability.cast.point) with count == 0 -> calls Stop() on reach (2EEE9C4).
    let mut miss = base.clone();
    miss.ability_mut(&attack).cast.point = dest;
    miss.ability_mut(&attack).cast.input = Some(ObjectPtr::new(&miss, enemy));
    let shot = miss
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack.clone()),
            start: Aim::Fixed([dest.0 - 0.2, dest.1, 0.]),
            target: Aim::Fixed([dest.0, dest.1, 0.]),
        })
        .unwrap();
    assert!(miss.shot(shot).adjustable);
    miss.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
    assert!(miss.shot(shot).reached);
    assert_eq!(miss.shot(shot).count, 0);
    assert!(miss.shot(shot).stopped);

    // Counterexample: reaches with count > 0 -> does NOT call Stop() on reach, and tracks firstPullBackDestination.
    let mut hit = base.clone();
    hit.ability_mut(&attack).cast.point = dest;
    hit.ability_mut(&attack).cast.input = Some(ObjectPtr::new(&hit, enemy));
    let shot = hit
        .launch(Launch {
            data: &data,
            from: Origin::Ability(attack),
            start: Aim::Fixed([dest.0 - 0.2, dest.1, 0.]),
            target: Aim::Fixed([dest.0, dest.1, 0.]),
        })
        .unwrap();
    hit.shot_mut(shot).count = 1;
    hit.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
    assert!(hit.shot(shot).reached);
    assert!(!hit.shot(shot).stopped);
    assert_eq!(hit.shot(shot).position, [dest.0, dest.1, 0.]);
}

/// 2E9FB5C: Gladiia's harpoon gains `delta_force` on a target outside `range_radius` and pulls with the sum.
#[test]
fn b3_glady_pulls_harder_only_from_outside_the_radius() {
    let data = Shipped::open()
        .projectile("projectile_chr_glady_s1_logic")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.release_from_blocker(enemy);
    b.overwrite_raw(
        enemy,
        crate::engine::Attribute::MassLevel,
        Fp::from(3),
        true,
    );
    let [x, y, _] = b.root_position(owner);
    b.set_position(enemy, (x + 2., y));
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    // The prefab alone has the radius -1 and no gain (2E9FC9C).
    for (radius, pulled) in [(Some(1.5), true), (Some(2.), false), (None, false)] {
        let mut b = b.clone();
        b.write(Some(&board), "force", BlackboardValue::Number(-1.));
        b.write(Some(&board), "delta_force", BlackboardValue::Number(3.));
        if let Some(radius) = radius {
            b.write(
                Some(&board),
                "range_radius",
                BlackboardValue::Number(radius),
            );
        }
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed(b.root_position(enemy)),
                target: Aim::Unit(ObjectPtr::new(&b, enemy)),
            })
            .unwrap();
        assert!(b.hit_with(shot, enemy, false));
        for _ in 0..3 {
            b.on_tick(|_, _| {});
        }
        assert_eq!(b.is_pulled(enemy), pulled, "{radius:?}");
    }
}

/// 2ECC5A4: the vortex of Gladiia pulls whom it hits for `_pullDuration`, unless its force is no more than their mass.
#[test]
fn b3_glady_vortex_pulls_for_half_a_second_by_force() {
    let mut shipped = Shipped::open();
    let key = "projectile_chr_glady_s3_2";
    let data = shipped.projectile(key).unwrap();
    let field = ("VortexMultiHitBehaviour", "_pullDuration");
    shipped.set(AssetKind::Projectile, key, field, json!("3e800000"));
    let short = shipped.projectile(key).unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.release_from_blocker(enemy);
    let mass = crate::engine::Attribute::MassLevel;
    b.overwrite_raw(enemy, mass, Fp::from(2), true);
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let board = b.ability(&attack).board.clone();
    let [x, y, z] = b.root_position(enemy);
    let pulled = |data: &std::sync::Arc<crate::entity::ProjectileData>, force: f32| {
        let mut b = b.clone();
        for (key, value) in [("force", force), ("interval", 5.), ("max_target", 3.)] {
            b.write(Some(&board), key, BlackboardValue::Number(value));
        }
        b.launch(Launch {
            data,
            from: Origin::Ability(attack.clone()),
            start: Aim::Fixed([x + 0.8, y, z]),
            target: Aim::Fixed([x + 0.8, y, z]),
        })
        .unwrap();
        let mut frames = 0;
        for _ in 0..40 {
            b.on_tick(|_, _| {});
            frames += u32::from(b.is_pulled(enemy));
        }
        frames
    };
    // Its own ticks count down 15 frames, and the tick that begins it is the first of them.
    assert_eq!(pulled(&data, 3.), 14);
    assert_eq!(pulled(&short, 3.), 7);
    assert_eq!(pulled(&data, -3.), 0);
}

/// 2EBE74C: without `_onlyCheckHitWhenReachTarget` the chain hits by its timer.
#[test]
fn pasngr_chain_hits_by_its_interval_and_not_on_arrival() {
    let shipped = Shipped::open();
    let data = shipped.projectile("projectile_chr_pasngr_s3").unwrap();
    let attack = shipped
        .ability(AssetKind::Character, "char_472_pasngr", "RangedAttack")
        .unwrap();
    let (mut b, _, owner) = edited_neighbours(|run| {
        // The attack gives the sluggish buff by this template.
        run.templates.entry("empty".into()).or_default();
    });
    let first = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let next = b
        .spawn_with_route(MAIN, "enemy_1000_gopro_2", route, &Default::default())
        .unwrap();
    b.set_position(first, (2., 1.));
    b.set_position(next, (3., 1.));
    b.unit_mut(owner).searches = attack.searches.into();
    b.set_up_searches(owner);
    let a = b.make_abilities(owner, &attack.specs).pop().unwrap();
    let mut board = Blackboard::default();
    board.put("chain.max_target", BlackboardValue::Number(2.));
    board.put("interval", BlackboardValue::Number(0.5));
    b.give_ability(
        &a,
        owner,
        &Assignment {
            family: Family::General,
            signal: None,
            board: board.into(),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    let at = b.root_position(first);
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(a.clone()),
            start: Aim::Fixed(at),
            target: Aim::Unit(ObjectPtr::new(&b, first)),
        })
        .unwrap();
    b.reach(shot);
    assert!(!b.was_hit(shot, first) && !b.was_hit(shot, next));
    let losses: Vec<_> = (0..40)
        .map(|_| {
            let hp = b.unit(next).hp;
            b.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
            hp - b.unit(next).hp
        })
        .collect();
    // Once: the clock of the battle stands still, so that both stay among those hit.
    let hits: Vec<_> = (0..40).filter(|&i| losses[i] > Fp::default()).collect();
    assert_eq!(hits, [14]);
    assert!(b.was_hit(shot, first) && b.was_hit(shot, next));
}

/// 2EF3448 and 2EC7A68: the fire of enemy_1563_fthlgj crosses the map along the row of its target, whatever its start,
/// and lights each tile once before it arrives.
#[test]
fn b3_fthlgj_fire_crosses_the_row_and_lights_each_tile_once() {
    let mut shipped = Shipped::open();
    let key = "projectile_enemy_fthlgj_s3_main_lstart";
    let data = shipped.projectile(key).unwrap();
    let field = ("TargetTileLRFarthestMovement", "_isLeftToRight");
    shipped.set(AssetKind::Projectile, key, field, json!(0));
    let back = shipped.projectile(key).unwrap();
    let (b, owner, _) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let [x, y, z] = b.root_position(owner);
    let last = b.map().width as i32 - 1;
    for (data, from) in [(&data, 0), (&back, last)] {
        let mut b = b.clone();
        let target = Aim::Fixed([x + 1., y, z]);
        let shot = b
            .launch(Launch {
                data,
                from: Origin::Ability(attack.clone()),
                start: Aim::Fixed([x, y + 1., z]),
                target,
            })
            .unwrap();
        assert_eq!(b.shot(shot).position[0], from as f32);
        assert_eq!(b.shot(shot).position[1], y);
        let mut lit = Vec::new();
        for _ in 0..90 {
            let before = b.shots();
            b.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
            for new in b.shots() {
                if before.contains(&new) {
                    continue;
                }
                let id = new.lock(&b).unwrap();
                assert_eq!(&*b.shot(id).data.key, "projectile_enemy_fthlgj_burn_s3");
                lit.push(b.shot(id).position[0].round() as i32);
            }
            if b.shot(shot).reached {
                break;
            }
        }
        assert!(b.shot(shot).reached);
        let mut row: Vec<_> = (0..=last).collect();
        if from != 0 {
            row.reverse();
        }
        // The last one is lit unless it arrives in the tick that enters it.
        assert_eq!(lit, row[..lit.len()]);
        assert!(lit.len() >= row.len() - 1);
    }
}
