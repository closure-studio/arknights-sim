//! RandomHitEffectBehaviour: verified cosmetic effects still consume a battle choice.
use super::read::Row;
use crate::engine::{BattleController, InstanceId, projectile::ProjectilePart};
use crate::entity::PartRef;
use crate::read::{Result, Rule::Projectiles, Unused};
use std::sync::Arc;

#[derive(Debug)]
struct RandomHit {
    trace_only: bool,
    exclude_trace: bool,
    clear_on_stop: bool,
    effects: Vec<String>,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    r.flags(
        Projectiles,
        &[
            ("_replaceHitEffectAfterFirstHit", 0),
            ("_replaceMainEffectWhenReach", 0),
        ],
    );
    r.ignore(
        Unused::Native,
        &["_repalceEffectsWhenHit", "_mainEffectToReplace"],
    );
    r.ignore(
        Unused::Battle,
        &[
            "_onlyPlayHitEffectOnce",
            "_clearPlayEffectOnStop",
            "_clearEffectsOnTileOnStop",
            "_clearReachedEffectWhenStop",
            "_alwaysPlayStartEffects",
            "_playStartEffectOnlyOnProjectile",
            "_useSourceFaceVector",
            "_useSourceFaceVectorOnHit",
            "_useSourceFaceVectorOnStart",
            "_forceReachTargetGround",
            "_followTargetGround",
            "_useTraceTargetWhenReach",
            "_setReachEffectOnProjectile",
            "_syncEffectScaleViaProjectile",
        ],
    );
    Ok(Arc::new(RandomHit {
        trace_only: r.truth("_onlyPlayHitEffectOnTraceTarget")?,
        exclude_trace: r.truth("_onlyPlayHitEffectOnNotTraceTarget")?,
        clear_on_stop: r.truth("_clearHitEffectOnStop")?,
        effects: r.words("_randomEffectsWhenHit")?,
    }))
}

impl ProjectilePart for RandomHit {
    // 2EB7974 calls the base first (empty lists), then selects independently of its once flag.
    fn hit(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        if !b.alive(target) {
            return;
        }
        let trace = b.shot_target(me.projectile) == Some(target);
        if self.trace_only && !trace
            || self.exclude_trace && trace
            || self.clear_on_stop && b.shot(me.projectile).stopped
        {
            return;
        }
        // 2EB7EFC / 2EB8068: an empty list never reaches Uniform.
        if !self.effects.is_empty() {
            b.random_imp().uniform(&self.effects);
        }
    }
}

#[test]
fn b6_stmkgt_draws_only_for_eligible_hits() {
    use crate::engine::{
        ObjectPtr, edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::entity::Aim;
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    use serde_json::json;

    let key = "projectile_enemy_stmkgt_s";
    let mut shipped = Shipped::open();
    let (b, owner, target) = edited_neighbours(|_| {});
    let draws = |shipped: &Shipped| {
        let mut b = b.clone();
        let shot = b
            .launch(Launch {
                data: &shipped.projectile(key).unwrap(),
                from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([1., 1., 0.]),
                target: Aim::Unit(ObjectPtr::new(&b, target)),
            })
            .unwrap();
        let before = b.random_imp().drawn;
        b.common_shot_hit(shot, target);
        b.random_imp().drawn - before
    };
    assert_eq!(draws(&shipped), 1);
    let class = "RandomHitEffectBehaviour";
    shipped.set(
        AssetKind::Projectile,
        key,
        (class, "_onlyPlayHitEffectOnNotTraceTarget"),
        json!(1),
    );
    assert_eq!(draws(&shipped), 0);
    shipped.set(
        AssetKind::Projectile,
        key,
        (class, "_randomEffectsWhenHit"),
        json!(["not_indexed"]),
    );
    assert!(
        shipped
            .projectile(key)
            .unwrap_err()
            .to_string()
            .contains("not_indexed")
    );
}
