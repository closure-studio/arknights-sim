use super::*;
use crate::engine::{Attribute, context::AttackInfo};
use crate::entity::DamageType::{Arts, Physical, Pure};

#[test]
fn chen3_only_changes_type_for_a_strict_damage_advantage() {
    let key = "common_weak_damage_buff";
    let branch = &template(key)["eventToActions"]["ON_CALCULATE_DAMAGE"][1]["_succeedNodes"][1];
    let change = checked_node(branch["_succeedNodes"][0].clone(), "_damageType");
    let weak = node(key, "WeakDamage", "_sourceType");
    let (mut b, _, target, mut s) = owner();
    s.atk_info = AttackInfo::new(Fp::from(100), Arts, Fp::from(1));
    assert!(b.run_actions(&change, None, BUFF, &mut s));
    assert_eq!(s.atk_info.damage, Some(Physical));
    let magical = checked_node(
        branch["_failNodes"][0]["_succeedNodes"][0].clone(),
        "_damageType",
    );
    assert!(b.run_actions(&magical, None, BUFF, &mut s));
    assert_eq!(s.atk_info.damage, Some(Arts));
    let hp = b.unit(target).hp;
    for (def, res, original, want) in [
        (50, 0, Physical, Arts),
        (0, 0, Physical, Physical),
        (0, 0, Arts, Arts),
        (0, 50, Arts, Physical),
        (50, 0, Pure, Pure),
    ] {
        b.unit_mut(target).overwrite(Attribute::Def, Fp::from(def));
        b.unit_mut(target).overwrite(Attribute::Res, Fp::from(res));
        s.atk_info.damage = Some(original);
        assert_eq!(b.run_actions(&weak, None, BUFF, &mut s), original != Pure);
        assert_eq!(s.atk_info.damage, Some(want));
        assert_eq!(b.unit(target).hp, hp);
    }
}
