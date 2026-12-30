use super::*;
use crate::engine::FIXED_DELTA_TIME_FP;

#[test]
fn tinman_aura_tracks_the_current_shots_and_removes_only_its_grants() {
    let (mut battle, owner, target) = both();
    let aura = attach(
        &mut battle,
        owner,
        (Module, "tinman_equip_1_1_p1", "ProjectileAuraAbility"),
        &[],
    );
    let projectile = SHIPPED
        .projectile("projectile_chr_tinman_s1_logic")
        .unwrap();
    let shot = battle
        .launch(Launch {
            data: &projectile,
            from: Origin::Ability(aura.clone()),
            start: battle.aim_at(owner, MountKind::HIT),
            target: battle.aim_at(target, MountKind::HIT),
        })
        .unwrap();
    let key = "tinman_e_002[tr]";
    assert_eq!(buffs(&battle, owner, key), 0);
    battle.tick_ability(&aura, FIXED_DELTA_TIME_FP);
    let granted = battle.enabled_buffs(owner, key, By::Anyone).next().unwrap();
    let mut empty = battle.clone();
    empty.stop_shot(shot);
    for current in [&mut battle, &mut empty] {
        current.tick_ability(&aura, FIXED_DELTA_TIME_FP);
    }
    assert!(battle.unit(owner).buffs.acts(granted.uid));
    assert_eq!(buffs(&battle, owner, key), 1);
    assert!(empty.unit(owner).buffs.is_finished(granted.uid));
    assert_eq!(buffs(&empty, owner, key), 0);
}
