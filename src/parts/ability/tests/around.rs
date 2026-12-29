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
    b.cast_on_target(a, Some(target), &effects);
    b.shots()
        .into_iter()
        .filter(|p| !before.contains(p))
        .map(|p| {
            let shot = b.shot(p.lock(b).unwrap());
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
}

#[test]
fn the_ring_reads_overrides_on_assignment_and_faces_the_body_only_when_asked() {
    let mut own = isolated();
    own.set(
        REED.0,
        REED.1,
        (REED.2, "_clearProjectilesWhenDetached"),
        json!(1),
    );
    for forward in [false, true] {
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
        let before = b.shots();
        assert_eq!(volley(&mut b, &a, other), [want]);
        let live = b.shots().into_iter().find(|p| !before.contains(p)).unwrap();
        b.detach_ability(&a);
        frames(&mut b, 1);
        assert!(live.lock(&b).is_none());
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
