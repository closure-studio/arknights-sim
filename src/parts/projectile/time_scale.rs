//! ScaleAtkScaleViaTimeRatioBehaviour (29D738C) changes the bound hits, not the ability's list.
use super::read::Row;
use crate::engine::{BattleController, Fp, InstanceId, projectile::ProjectilePart};
use crate::entity::{PartRef, ProjectileEvent};
use crate::read::{
    Result,
    Rule::{Data, Projectiles},
    Unused,
};
use std::sync::Arc;

#[derive(Debug)]
struct Key {
    time: f32,
    value: f32,
    left: f32,
    right: f32,
}
#[derive(Debug)]
struct TimeScale {
    min: String,
    max: String,
    keys: Vec<Key>,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    let min = r.word("_minKey")?.unwrap_or_default();
    let max = r
        .word("_maxKey")?
        .ok_or_else(|| r.reject("_maxKey", Data("require the scale key")))?;
    let mut keys = Vec::new();
    r.below("_scaleCurve", &mut |curve| {
        curve.each("m_Curve", &mut |key| {
            if key.whole("weightedMode")? != 0 {
                return Err(key.reject("weightedMode", Projectiles("require an unweighted curve")));
            }
            key.ignore(Unused::Native, &["inWeight", "outWeight"]);
            keys.push(Key {
                time: key.real("time")?,
                value: key.real("value")?,
                left: key.real("inSlope")?,
                right: key.real("outSlope")?,
            });
            Ok(())
        })?;
        // timeRatio is clamped, so neither wrap mode is consulted for a covering curve.
        if keys.first().is_none_or(|k| k.time > 0.)
            || keys.last().is_none_or(|k| k.time < 1.)
            || keys.windows(2).any(|p| p[0].time >= p[1].time)
        {
            return Err(curve.reject(
                "m_Curve",
                Projectiles("require increasing keys covering 0..1"),
            ));
        }
        curve.ignore(
            Unused::Native,
            &["m_PreInfinity", "m_PostInfinity", "m_RotationOrder"],
        );
        Ok(())
    })?;
    Ok(Arc::new(TimeScale { min, max, keys }))
}

impl TimeScale {
    // 29D7538: Unity AnimationCurve.Evaluate, unweighted Hermite segments.
    fn evaluate(&self, t: f32) -> f32 {
        let i = self.keys.partition_point(|k| k.time <= t);
        let a = &self.keys[i - 1];
        let Some(b) = self.keys.get(i) else {
            return a.value;
        };
        if a.right.is_infinite() || b.left.is_infinite() {
            return a.value;
        }
        // libunity 6FC190–6FC290, 6FD704–6FD740: normalizing x changes the last bits.
        let dx = (b.time - a.time).max(0.0001);
        let inv = 1. / dx;
        let inv2 = inv * inv;
        let dy = b.value - a.value;
        let d1 = dx * a.right;
        let d2 = dx * b.left;
        let c0 = (d1 + d2 - dy - dy) * inv2 * inv;
        let c1 = (dy + dy + dy - d1 - d1 - d2) * inv2;
        let x = t - a.time;
        ((x * c0 + c1) * x + a.right) * x + a.value
    }
}

impl ProjectilePart for TimeScale {
    fn hit(&self, b: &mut BattleController, me: PartRef, _: InstanceId) {
        let shot = b.shot(me.projectile);
        let board = Some(&shot.payload.board);
        let max = Fp::from_float(
            b.board(board)
                .number(&self.max)
                .expect("required maximum scale (4351B9C)"),
        );
        let min = b.fp(board, &self.min, 1.);
        // 29D75A4 / 99E9ADC: the curve result itself can be above one.
        let scale = (max - min) * Fp::from_float(self.evaluate(shot.time_ratio())) + min;
        let list = shot.payload.actions[ProjectileEvent::HitObject as usize].clone();
        for hit in list.nodes().filter_map(|node| node.damage_hit()) {
            b.hit_states.get_mut(hit).scale = scale; // 29D7878
        }
    }
}

#[test]
fn shipped_time_scale_at_flight_ticks() {
    use crate::engine::{
        BlackboardValue::Number,
        FIXED_DELTA_TIME_FP, edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::entity::Aim;
    use crate::stage::{AssetKind::Projectile, prefab::shipped::Shipped};

    let mut shipped = Shipped::open();
    let heyak = "projectile_chr_heyak_s3";
    // Isolate the shipped curve and lifetime from two unsupported flight delays.
    for field in [
        ("SimpleProjectile", "_randomDelayToBorn"),
        ("FarthestPointMovement", "_delayToReachAfterHit"),
    ] {
        shipped.set(Projectile, heyak, field, serde_json::json!("00000000"));
    }
    let (b, _, owner) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let damage = b.damage_node(&a).unwrap();
    // Both sampled segments have c0 = c1 = 0 in f32: x * 0x40108831 or x * 0xbfd55555 + 1.
    let samples = [
        (1, 0x3c9a_2ad5),
        (29, 0x3f0b_b6d1),
        (44, 0x3f53_fae5),
        (60, 0x3f80_0000),  // infinite outgoing tangent
        (121, 0x3f80_0000), // clamped end
    ];
    for (key, min, max, ticks) in [
        (heyak, "min_atk_scale", "max_atk_scale", &samples[..]),
        (
            "projectile_chr_melnte_s2",
            "scale",
            "atk_scale",
            &[(10, 0x3ce3_9100)],
        ),
    ] {
        let mut b = b.clone();
        let id = b
            .launch(Launch {
                data: &shipped.projectile(key).unwrap(),
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed([3., 3., 0.]),
                target: Aim::Fixed([5., 3., 0.]),
            })
            .unwrap();
        let board = b.shot(id).payload.board.clone();
        b.write(Some(&board), min, Number(0.));
        b.write(Some(&board), max, Number(1.));
        for &(tick, bits) in ticks {
            let mut trial = b.clone();
            trial.shot_mut(id).time = FIXED_DELTA_TIME_FP * Fp::from(tick);
            assert!(trial.hit_with(id, target, true));
            assert_eq!(
                trial.hit_state(&damage).scale.as_float().to_bits(),
                bits,
                "{key} tick {tick}"
            );
        }
    }
}

#[test]
fn b5_melnte_scales_only_damage_in_the_launched_hit_list() {
    use crate::engine::{
        BlackboardValue::Number,
        action::ActionList,
        edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::entity::{Aim, DamageType, NORMAL, RANGED};
    use crate::parts::node::hit::{Damage, Heal};
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_melnte_s2")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let id = b
        .launch(Launch {
            data: &data,
            from: Origin::Unit(owner, a),
            start: Aim::Fixed([3., 3., 0.]),
            target: Aim::Fixed([5., 3., 0.]),
        })
        .unwrap();
    let board = b.shot(id).payload.board.clone();
    b.write(Some(&board), "atk_scale", Number(3.));
    b.write(Some(&board), "scale", Number(1.));
    let damage = b.make_hit(Fp::from(7));
    let heal = b.make_hit(Fp::from(7));
    let list = ActionList::new(vec![
        Box::new(Damage {
            state: damage.clone(),
            kind: DamageType::Pure,
            way: RANGED,
            attack: NORMAL,
            dynamic: false,
            cached: None,
        }),
        Box::new(Heal {
            state: heal.clone(),
            hp_ratio: false,
            continuous: false,
            force_cached: false,
            ignore_free: false,
        }),
    ]);
    b.register_actions(id, ProjectileEvent::HitObject, &list, false, false);
    b.shot_mut(id).life = Fp::from(1);
    for (time, scale) in [(0.25, 3), (0.55, 2), (1., 1)] {
        let mut trial = b.clone();
        trial.shot_mut(id).time = Fp::from_float(time);
        assert!(trial.hit_with(id, target, true));
        assert_eq!(trial.hit_state(&damage).scale, Fp::from(scale));
        assert_eq!(trial.hit_state(&heal).scale, Fp::from(7));
    }
    assert_eq!(b.hit_state(&damage).scale, Fp::from(7));
}
