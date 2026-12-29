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
    let field = "_createNewProjectileWhenCastOnTarget";
    own.set(REED.0, REED.1, (REED.2, field), json!(1));
    let why = own
        .ability(REED.0, REED.1, REED.2)
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains(field), "{why}");
}
