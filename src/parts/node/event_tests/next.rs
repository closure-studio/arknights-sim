use super::*;
use crate::entity::DamageType;

#[test]
fn clemnt_checks_attack_info_independently_of_the_modifier() {
    let key = "clemnt_t1[dice_damage]";
    let test = node(key, "CheckDamageType", "_damageType");
    let (mut b, id, _, mut s) = owner();
    s.modifier = Modifier::heal(Fp::from(1), None, ObjectPtr::new(&b, id));
    for (kind, want) in [(DamageType::Physical, true), (DamageType::Arts, false)] {
        s.atk_info.damage = Some(kind);
        assert_eq!(b.run_actions(&test, None, BUFF, &mut s), want);
    }
    let mut raw = row(key, "CheckDamageType");
    raw["_checkAttackInfo"] = json!(false);
    assert!(b.run_actions(&load(json!([raw])).unwrap(), None, BUFF, &mut s));
}

#[test]
fn ascln_counts_highlands_in_the_rotated_cross() {
    let key = "ascln_t_2";
    let gate = node(key, "CheckHeightTypeInRange", "_condType");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let h = Some(&h);
    let tiles = b.footprint("x-5", b.grid(id), b.unit(id).direction);
    for p in tiles {
        if b.on_map(p) {
            b.tile_mut(p).highland = false;
        }
    }
    assert!(!b.run_actions(&gate, h, BUFF, &mut s));
    let at = b.grid(id);
    b.tile_mut(at).highland = true;
    assert!(b.run_actions(&gate, h, BUFF, &mut s));
    b.write(h, "cnt", V::Number(2.));
    assert!(!b.run_actions(&gate, h, BUFF, &mut s));
}

#[test]
fn billro_requires_affecting_while_yukari_accepts_a_displayed_buff() {
    let billro = node(
        "billro_s_1[eff_cond]",
        "CheckCharSkillAffecting",
        "_checkTargetHost",
    );
    let yukari = node(
        "yukari_e_002_tr[check]",
        "CheckCharSkillAffecting",
        "_checkSpShowedBuff",
    );
    let (mut b, id, mut s) = values::with_skill();
    b.set_sp_showed_buff(id, s.buff, Some(false));
    b.skill_mut(id).state.locked_progress = Some(Fp::from(0));
    assert!(!b.run_actions(&billro, None, BUFF, &mut s));
    assert!(b.run_actions(&yukari, None, BUFF, &mut s));
    b.set_sp_showed_buff(id, s.buff, Some(true));
    assert!(!b.run_actions(&yukari, None, BUFF, &mut s));
    b.skill_mut(id).state.locked_progress = Some(Fp::from(1));
    assert!(b.run_actions(&billro, None, BUFF, &mut s));
    assert!(b.run_actions(&yukari, None, BUFF, &mut s));
}

#[test]
fn cetsyr_copies_the_next_projectile_key_to_the_named_ability() {
    templates(&["cetsyr_s_3"], &Blackboard::default()).unwrap();
    let events = &template("cetsyr_s_3")["eventToActions"];
    let start = checked_node(events["ON_BUFF_START"][1].clone(), "_fromBlackboardKeys");
    let finish = checked_node(events["ON_BUFF_FINISH"][1].clone(), "_assignString");
    let (mut b, id, mut s) = values::with_skill();
    let a = b.unit(id).attached[0].clone();
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "1".into();
    let dest = b.ability(&a).board.clone();
    let key = "next_projectile_key";
    let h = b.boards.insert(Blackboard::default());
    b.write(
        Some(&h),
        key,
        V::String("projectile_chr_cetsyr_talent_s3".into()),
    );
    b.write(
        Some(&h),
        "default_projectile_key",
        V::String("projectile_chr_cetsyr_talent".into()),
    );
    for (list, want) in [
        (&start, "projectile_chr_cetsyr_talent_s3"),
        (&finish, "projectile_chr_cetsyr_talent"),
    ] {
        assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&dest)).text(key), Some(want));
    }
    b.remove_board_key(&h, key);
    assert!(b.run_actions(&start, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).number(key), Some(0.));
    assert_eq!(b.board(Some(&dest)).text(key), None);
}
