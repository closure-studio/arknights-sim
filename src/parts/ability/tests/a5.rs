use super::*;

const ORCHD2: (AssetKind, &str, &str) =
    (Character, "char_1048_orchd2", "MultiRangedAttackWithSalvo");
fn orchd2(shipped: &Shipped) -> (BattleController, AbilityRef, InstanceId) {
    let (mut b, id, target) = both();
    b.unit_mut(id).clips = Shipped::clips(ORCHD2.1);
    let a = attach_of(shipped, &mut b, id, ORCHD2, &[]);
    (b, a, target)
}

/// 3032388 and 30328FC: three for each target, each beside it by the offset of its number, and none beyond the list.
#[test]
fn orchd2_fires_a_salvo_with_an_offset_for_each_of_its_shots() {
    use crate::entity::PartRef;
    use crate::parts::projectile::movement::Motion;
    let without = |field| checks::changed(ORCHD2, ORCHD2.2, &[(field, json!(0))]);
    let cases: [(_, _, &[f32]); 4] = [
        (&*SHIPPED, 1, &[0., 0.2, -0.2]),
        (&SHIPPED, 2, &[0., 0.2, -0.2, 0., 0., 0.]),
        (&without("_useSalvo"), 1, &[0.]),
        (&without("_useTargetPosOffset"), 1, &[0., 0., 0.]),
    ];
    for (shipped, targets, sides) in cases {
        let (mut b, a, target) = orchd2(shipped);
        let effects = b.ability_effects(&a);
        // The second cast counts from the start again.
        for _ in 0..2 {
            let before = b.shots();
            b.cast_start(&a);
            for _ in 0..targets {
                b.cast_on_target(&a, Some(target), &effects);
            }
            let found = b.shots().into_iter().filter(|p| !before.contains(p));
            let ends: Vec<[f32; 3]> = found
                .map(|p| {
                    let projectile = p.lock(&b).unwrap();
                    let index = b.shot(projectile).movement.unwrap();
                    b.shot_part::<Motion>(PartRef { projectile, index }).target
                })
                .collect();
            assert_eq!(ends.len(), sides.len());
            // All sides lie on one line through the target, across the flight.
            let side = |i: usize| -> [f32; 3] { std::array::from_fn(|n| ends[i][n] - ends[0][n]) };
            for (i, &wanted) in sides.iter().enumerate() {
                let off = side(i);
                let long = off.iter().map(|v| v * v).sum::<f32>().sqrt();
                assert!((long - wanted.abs()).abs() < 1e-3, "{i} {ends:?}");
                if wanted < 0. {
                    let sum: f32 = off.iter().zip(side(1)).map(|(a, b)| a * b).sum();
                    assert!((sum + 0.04).abs() < 1e-3, "{i} {ends:?}");
                }
            }
        }
    }
}

/// 31112D8: each cast takes the next group, and the last is followed by the first.
#[test]
fn orchd2_takes_turns_between_its_two_attack_animations() {
    let (mut b, a, target) = orchd2(&SHIPPED);
    let (x, y) = b.ability_position(b.ability_owner(&a));
    for (to, names) in [
        ((x + 1., y), ["Attack_1", "Attack_2", "Attack_1"]),
        (
            (x, y - 1.),
            ["Attack_Down_2", "Attack_Down_1", "Attack_Down_2"],
        ),
    ] {
        b.set_position(target, to);
        for name in names {
            cast(&mut b, &a, target);
            let play = b.unit(b.ability_owner(&a)).playback.as_ref().unwrap();
            assert_eq!(play.face.name.as_ref(), name);
            b.interrupt_ability(&a);
        }
    }
    let error = checks::changed(
        ORCHD2,
        "CycleThreePartAnimation",
        &[("_animGroups", json!([]))],
    );
    let error = error.ability(ORCHD2.0, ORCHD2.1, ORCHD2.2).err().unwrap();
    assert!(error.to_string().contains("_animGroups"), "{error}");
}
