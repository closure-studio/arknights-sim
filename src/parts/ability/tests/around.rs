use super::*;

const REED: (AssetKind, &str, &str) = (Skill, "skchr_reed2_2", "AroundTargetRangedAttack");

// Set targets directly: postfilter 47 and the orbit movement are separate components.
fn isolated() -> Shipped {
    let mut own = checks::changed(
        REED,
        REED.2,
        &[("_projectileKey", json!("projectile_angel"))],
    );
    own.set(
        REED.0,
        REED.1,
        ("AdvancedSelector", "_postFilter"),
        json!(0),
    );
    own
}
fn volley(b: &mut BattleController, a: &AbilityRef, target: InstanceId) -> Vec<[f32; 3]> {
    let before = b.shots();
    let effects = b.ability_effects(a);
    let at = b.trace().unwrap().len();
    b.cast_on_target(a, Some(target), &effects);
    // The base target handler would record Effect before applying its attachments.
    assert!(
        !b.trace().unwrap()[at..]
            .iter()
            .any(|r| matches!(r.event, Event::Effect { .. }))
    );
    b.shots()
        .into_iter()
        .filter(|p| !before.contains(p))
        .map(|p| {
            let projectile = p.lock(b).unwrap();
            let shot = b.shot(projectile);
            let index = shot.movement.unwrap();
            let motion: &crate::parts::projectile::movement::Motion =
                b.shot_part(crate::entity::PartRef { projectile, index });
            assert_eq!(
                Some(motion.target),
                b.aim_point(&b.aim_at(target, MountKind(0))).unwrap()
            );
            assert_eq!(shot.trace.unwrap().lock(b), Some(target));
            shot.position
        })
        .collect()
}

#[test]
fn b3_lrmzrd_keeps_shots_across_casts_and_mirrors_only_the_start() {
    let (mut b, owner, target) = two();
    let from = (
        Enemy,
        "enemy_1431_lrmzrd",
        "RangedAttackWithProjectilesRotatingAround",
    );
    let a = attach(
        &mut b,
        owner,
        from,
        &[("radius", 1.25), ("projectile_count_each_trigger", 2.)],
    );
    let [x, y, z] = b.root_position(target);
    let before = b.shots();
    let effects = b.ability_effects(&a);
    for left in [false, true] {
        b.unit_mut(owner).left = left;
        b.cast_start(&a);
        b.cast_on_target(&a, Some(target), &effects);
    }
    let shots: Vec<_> = b
        .shots()
        .into_iter()
        .filter(|p| !before.contains(p))
        .collect();
    assert_eq!(shots.len(), 4);
    for (i, p) in shots.iter().enumerate() {
        let shot = b.shot(p.lock(&b).unwrap());
        assert!(!shot.stopped);
        assert_eq!(shot.trace.unwrap().lock(&b), Some(target));
        assert_eq!(shot.position, [x + if i < 2 { 1.25 } else { -1.25 }, y, z]);
    }
    b.detach_ability(&a);
    assert!(
        shots
            .iter()
            .all(|p| p.lock(&b).is_none_or(|id| b.shot(id).stopped))
    );
}

#[test]
fn b3_lrmzrd_detach_stops_a_reused_fireball_but_not_another_object() {
    let (mut b, first, second) = two();
    let from = (
        Enemy,
        "enemy_1431_lrmzrd",
        "RangedAttackWithProjectilesRotatingAround",
    );
    let a = attach(&mut b, first, from, &[]);
    let other = attach(&mut b, second, from, &[]);
    let shoot = |b: &mut BattleController, a: &AbilityRef| {
        let effects = b.ability_effects(a);
        b.cast_on_target(a, Some(b.ability_owner(a)), &effects);
        *b.shots().last().unwrap()
    };
    let old = shoot(&mut b, &a);
    let host = b.shot(old.lock(&b).unwrap()).host;
    for reuse in [false, true] {
        let mut b = b.clone();
        if reuse {
            assert!(b.hit_with(old.lock(&b).unwrap(), second, false));
            assert!(old.lock(&b).is_none());
        }
        let next = shoot(&mut b, &other);
        assert_eq!(b.shot(next.lock(&b).unwrap()).host == host, reuse);
        b.detach_ability(&a);
        assert_eq!(next.lock(&b).is_none(), reuse);
    }
}

#[test]
fn b3_lrtsia_steps_by_whole_degrees_and_resets_on_assignment() {
    let (mut b, owner, _) = two();
    let from = (
        Enemy,
        "enemy_1554_lrtsia",
        "RangedAttackWithProjectilesRotatingAround",
    );
    let a = attach(
        &mut b,
        owner,
        from,
        &[("projectile_count_each_trigger", 7.)],
    );
    b.unit_mut(owner).left = false;
    let [x, y, z] = b.root_position(owner);
    let before = b.shots();
    let effects = b.ability_effects(&a);
    b.cast_on_target(&a, Some(owner), &effects);
    let shots: Vec<_> = b
        .shots()
        .into_iter()
        .filter(|p| !before.contains(p))
        .collect();
    assert_eq!(shots.len(), 7);
    let position = |i: usize| b.shot(shots[i].lock(&b).unwrap()).position;
    assert_eq!(position(0), [x + 1., y, z]);
    let (sin, cos) = 51_f32.to_radians().sin_cos();
    assert_eq!(position(1), [x + cos, y + sin, z].map(crate::math::round4));
    b.give_ability(&a, owner, &data(&[]));
    assert!(
        shots
            .iter()
            .all(|p| p.lock(&b).is_none_or(|id| b.shot(id).stopped))
    );
}

#[test]
fn x68_cetsyr_reads_the_local_transform_back_each_turn() {
    let (mut b, id, _) = edited_neighbours(|_| {});
    b.character_mut(id).tile = crate::stage::GridPosition { row: 5, col: 6 };
    let a = attach(
        &mut b,
        id,
        (Character, "char_4134_cetsyr", REED.2),
        &[("cnt", 3.), ("range_radius", 1.15), ("dynamic_spd", 30.)],
    );
    let before = b.shots();
    b.cast_start(&a);
    assert_eq!(volley(&mut b, &a, id).len(), 3);
    let first = b.shots().into_iter().find(|p| !before.contains(p)).unwrap();
    let shot = first.lock(&b).unwrap();
    // 110-p5x-witness.1, uid 21: F1262, F1272 and F1320.
    let mut tick = 0;
    for (until, x, y) in [
        (2, 0x40a0caf2, 0x408c7fc0),
        (12, 0x40a4a736, 0x4087604e),
        (60, 0x40c0001c, 0x407666d2),
    ] {
        while tick < until {
            b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
            tick += 1;
        }
        let [px, py, _] = b.shot(shot).position;
        assert_eq!((px.to_bits(), py.to_bits()), (x, y), "tick {tick}");
    }
}

#[test]
fn x70_cetsyr_captures_the_key_then_reverses_live_positions_only_for_equal_counts() {
    let next = "projectile_chr_cetsyr_talent_s3";
    let (mut b, id, _) = edited_neighbours(|run| {
        run.shots
            .insert(next.into(), SHIPPED.projectile(next).unwrap());
    });
    let a = attach(
        &mut b,
        id,
        (Character, "char_4134_cetsyr", REED.2),
        &[("cnt", 3.), ("range_radius", 1.15)],
    );
    let board = b.ability(&a).board.clone();
    let before = b.shots();
    b.cast_start(&a);
    assert_eq!(volley(&mut b, &a, id).len(), 3);
    let damage = b.damage_node(&a).unwrap();
    assert_eq!(b.hit_state(&damage).scale, Fp::from(0));
    let old: Vec<_> = b
        .shots()
        .into_iter()
        .filter(|p| !before.contains(p))
        .collect();
    let [x, y, z] = b.tile_point(b.grid(id));
    for count in [3, 1] {
        let mut b = b.clone();
        b.write(Some(&board), "cnt", BlackboardValue::Number(count as f32));
        b.write(
            Some(&board),
            "next_projectile_key",
            BlackboardValue::String(next.into()),
        );
        b.cast_start(&a);
        b.remove_board_key(&board, "next_projectile_key");
        b.write(Some(&board), "atk_scale", BlackboardValue::Number(1.5));
        let mut positions = Vec::new();
        for p in &old {
            let shot = p.lock(&b).unwrap();
            b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
            positions.push(b.shot(shot).position.map(crate::math::round4));
        }
        let start = b.trace().unwrap().len();
        let points = volley(&mut b, &a, id);
        assert_eq!(b.hit_state(&damage).scale, Fp::from_float(1.5));
        let stopped: Vec<_> = b.trace().unwrap()[start..]
            .iter()
            .filter_map(|row| match row.event {
                Event::ProjStop { uid, .. } => Some(uid),
                _ => None,
            })
            .collect();
        assert_eq!(
            stopped,
            old.iter().rev().map(|p| p.cached_uid()).collect::<Vec<_>>()
        );
        if count == 3 {
            positions.reverse();
            assert_eq!(points, positions);
        } else {
            assert_eq!(points, [[x, y + 1.15, z]]);
        }
        for p in b.shots().into_iter().filter(|p| !before.contains(p)) {
            assert_eq!(b.shot(p.lock(&b).unwrap()).data.key.as_ref(), next);
        }
    }
}

#[test]
fn a_ring_starts_one_step_from_north_and_uses_the_targets_tile() {
    let own = isolated();
    let (mut b, id, other) = two();
    let a = attach_of(&own, &mut b, id, REED, &[]);
    let board = b.ability(&a).board.clone();
    b.write(Some(&board), "cnt", BlackboardValue::Number(1.));
    for target in [other, id] {
        let [x, y, z] = b.tile_point(b.root_tile(target).unwrap());
        let points = volley(&mut b, &a, target);
        assert_eq!(
            points,
            [
                [x - 0.433, y - 0.25, z],
                [x + 0.433, y - 0.25, z],
                [x, y + 0.5, z]
            ]
        );
    }
    let enemy = b.enemies().next().unwrap().0;
    let [x, y, z] = b.tile_point(b.root_tile(enemy).unwrap());
    b.set_position(enemy, (x + 0.25, y + 0.125));
    assert_eq!(volley(&mut b, &a, enemy)[2], [x, y + 0.5, z]);
}

#[test]
fn the_ring_reads_overrides_on_assignment_and_faces_the_body_only_when_asked() {
    let mut own = isolated();
    for (forward, clear) in [(false, true), (true, false)] {
        own.set(
            REED.0,
            REED.1,
            (REED.2, "_clearProjectilesWhenDetached"),
            json!(i32::from(clear)),
        );
        own.set(
            REED.0,
            REED.1,
            (REED.2, "_useCharacterDirectionAsForward"),
            json!(i32::from(forward)),
        );
        let (mut b, id, other) = two();
        let a = attach_of(
            &own,
            &mut b,
            id,
            REED,
            &[("cnt", 1.), ("range_radius", 1.25)],
        );
        b.set_direction(id, 1);
        let [x, y, z] = b.tile_point(b.grid(other));
        let want = if forward {
            [x + 1.25, y, z]
        } else {
            [x, y + 1.25, z]
        };
        let mut fire = || {
            let before = b.shots();
            b.cast_start(&a);
            assert_eq!(volley(&mut b, &a, other), [want]);
            b.shots().into_iter().find(|p| !before.contains(p)).unwrap()
        };
        let first = fire();
        let last = fire();
        b.detach_ability(&a);
        frames(&mut b, 1);
        assert!(first.lock(&b).is_some());
        assert_eq!(last.lock(&b).is_none(), clear);
    }
    let field = "_emitToInputPosWhenTargetIsInvalid";
    own.set(REED.0, REED.1, (REED.2, field), json!(1));
    let why = own
        .ability(REED.0, REED.1, REED.2)
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains(field), "{why}");
}
