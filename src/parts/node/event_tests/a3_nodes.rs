use super::*;

#[test]
fn ftshad_records_only_uncancelled_hp_delta() {
    let list = node(
        "trap_ftshad_passive[ep_damage]",
        "AssignModifierRealDeltaToBB",
        "_modifierTargetType",
    );
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Default::default());
    s.modifier = Modifier::hp(Fp::from(-8), ObjectPtr::new(&b, id));
    s.modifier.real_delta = Fp::from(-3);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("last_damage"), Some(-3));
    b.remove_board_key(&h, "last_damage");
    s.modifier.cancel(crate::engine::CancelReason::Miss);
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert!(!b.board(Some(&h)).has("last_damage"));
}

#[test]
fn ftshad_root_overlap_and_clear_distinguish_the_occupant() {
    let (mut b, id, other, mut s) = owner();
    let at = b.grid(id);
    for (mode, enabled) in [("M1", false), ("M0", true)] {
        let list = node(
            &format!("trap_ftshad_passive[{mode}]"),
            "SetTilesEnableOverlap",
            "_isEnable",
        );
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.tile(at).overlap, enabled);
        assert!(b.tile(b.grid(other)).overlap);
    }
    let list = node(
        "trap_ftshad_passive[M1]",
        "ClearOverlappedCharacterIfExist",
        "_targetType",
    );
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.alive(id));
    b.character_mut(id).tile = b.grid(other);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(!b.alive(other));
    assert!(b.alive(id));
}

#[test]
fn clemnt_reads_first_managed_shot_then_checks_real_tile() {
    use crate::{
        engine::projectile::{Launch, Origin},
        entity::Aim,
        stage::prefab::shipped::Shipped,
    };
    let list = node(
        "clemnt_s2[projectile_hit]",
        "AssignProjectileGridPosToBB",
        "_useSourceManagedProjectile",
    );
    let check = node(
        "clemnt_s2[projectile_hit]",
        "CheckEnemyRealReachableToTile",
        "_avoidObstacleLike",
    );
    let data = Shipped::open()
        .projectile("projectile_chr_yukari_s1_final")
        .unwrap();
    let loaded = templates(&["empty"], &Blackboard::default()).unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let to = moving_enemy(&mut b);
    let at = b.grid(to);
    let attack = b.unit(id).modes[b.unit(id).mode].attack.clone().unwrap();
    let p = b
        .launch(Launch {
            data: &data,
            from: Origin::Unit(id, attack),
            start: Aim::Tile(at),
            target: Aim::Unit(ObjectPtr::new(&b, to)),
        })
        .unwrap();
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, to, id));
    let h = b.boards.insert(Default::default());
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    let ptr = ObjectPtr::new(&b, p);
    b.managed_shots(id).push(ptr);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("projectile_col"), Some(at.col));
    assert_eq!(b.board(Some(&h)).int("projectile_row"), Some(at.row));
    assert!(b.run_actions(&check, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "projectile_col", V::Number(-1.));
    assert!(!b.run_actions(&check, Some(&h), BUFF, &mut s));
}
