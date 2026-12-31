use super::*;

#[test]
fn bgball_direction_compares_only_the_strict_board_axis() {
    let list = node(
        "bgball[reduce_damage_directional_left]",
        "IfTargetFromDirection",
        "_direction",
    );
    let (mut b, id, other, mut s) = owner();
    s.modifier = Modifier::damage(
        Fp::from(1),
        &s.atk_info,
        Some(ObjectPtr::new(&b, id)),
        ObjectPtr::new(&b, other),
    );
    let h = b.boards.insert(Default::default());
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "direction", V::Number(2.));
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn ftshad_profession_uses_the_pair_not_the_current_attack() {
    let mut raw = row("trap_ftshad_overlapped", "FilterSubProfessionAttackType");
    let (mut b, id, _, mut s) = owner();
    s.target = Some(id);
    let list = checked_node(raw.clone(), "_targetAttackType");
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    raw["_targetAttackType"] = json!("MAGICAL");
    assert!(!b.run_actions(&load(json!([raw])).unwrap(), None, BUFF, &mut s));
}

#[test]
fn ftshad_replaces_only_listed_modes_and_only_once() {
    let raw = row("trap_ftshad_target", "ReplaceAbilityDamageType");
    let (mut b, id, _, mut s) = owner();
    let mode = b.unit(id).modes[0].clone();
    let a = mode.attack.clone().unwrap();
    b.unit_mut(id).modes.truncate(1);
    let before = b.damage_node(&a).unwrap();
    let list = checked_node(raw, "_damageType");
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.damage_node(&a).unwrap(), before);
    b.unit_mut(id).modes.push(mode);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let after = b.damage_node(&a).unwrap();
    assert_ne!(after, before);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.damage_node(&a).unwrap(), after);
}

#[test]
fn flmlod_fixed_aoe_filters_the_source_layer() {
    use crate::entity::Element;
    let list = node(
        "flmlod_m4_enhance[shield]",
        "AOEElementDamage",
        "_isFixedEpDamage",
    );
    let (mut b, _, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    s.target = Some(id);
    let h = b.boards.insert(Default::default());
    b.write(Some(&h), "fire_damage", V::Number(10.));
    let before = b.unit(id).ep.left(Element::Fire);
    let mut other = b.clone();
    other.unit_mut(id).map_layer = crate::engine::PlayerSide::SideB;
    assert!(other.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(other.unit(id).ep.left(Element::Fire), before);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert!(b.unit(id).ep.left(Element::Fire) < before);
}

#[test]
fn ftsjc_scale_overwrites_the_shared_ep_node() {
    use crate::entity::Element;
    use crate::stage::{AssetKind::Enemy, prefab::shipped::Shipped};
    let list = node(
        "enemy_ftsjc[first_attack_finish]",
        "UpdateAttackElementDamageScale",
        "_epDamageRatioKey",
    );
    let (mut b, id, to, mut s) = owner();
    let found = Shipped::open()
        .ability(Enemy, "enemy_10067_ftsjc", "MeleeAttack")
        .unwrap();
    b.unit_mut(id).searches = std::sync::Arc::new(found.searches);
    b.set_up_searches(id);
    let a = b.make_abilities(id, &found.specs).pop().unwrap();
    b.give_ability(
        &a,
        id,
        &crate::entity::Assignment {
            family: crate::entity::Family::Combat,
            signal: None,
            board: Default::default(),
            range: crate::engine::RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    b.attach_ability(&a, id, false);
    let h = b.boards.insert(Default::default());
    let hits = b.basic_actions(&a).unwrap();
    let start = b.unit(to).ep.left(Element::Fire);
    for factor in [0., 1.] {
        b.write(Some(&h), "ep_damage_ratio_normal", V::Number(factor));
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        b.run_actions(&hits, Some(&h), BUFF, &mut s);
        assert_eq!(b.unit(to).ep.left(Element::Fire) < start, factor > 0.);
    }
}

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
