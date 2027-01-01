use super::*;

#[test]
fn dream_uid_is_instance_and_immediate_buff_still_succeeds() {
    let mut create = row("dctppr_deathrattle_listener", "CreateBuffToUid");
    create["_buff"]["templateKey"] = json!("empty");
    let raw = BTreeMap::from([("empty".into(), template("empty").clone())]);
    let (list, defs) = load_among(&raw, json!([create]), &mut None);
    let list = list.unwrap();
    let (mut b, _, other, mut s) = owner();
    std::sync::Arc::make_mut(&mut b.running_game().run)
        .templates
        .extend(defs);
    let uid = b.instance_uid(other);
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.write(
        Some(&h),
        "deathrattle_killer_uid",
        V::String(uid.to_string()),
    );
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn dream_face_changes_once_for_a_majority() {
    let turn = node(
        "enemy_murino_direction_listener",
        "FaceToLOrRViaMoreTargets",
        "_ownerType",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, enemy));
    let mut at = b.grid(id);
    at.col -= 4;
    b.set_position(enemy, at.center());
    b.unit_mut(enemy).left = true;
    assert!(b.run_actions(&turn, None, BUFF, &mut s));
    assert!(!b.unit(enemy).left);
    assert!(!b.run_actions(&turn, None, BUFF, &mut s));
}

#[test]
fn dream_delta_requires_matching_target_and_nonzero_change() {
    let filter = node(
        "dctppr_deathrattle_listener",
        "FilterByModifierDeltaType",
        "_deltaType",
    );
    let (mut b, id, _, mut s) = owner();
    let ptr = ObjectPtr::new(&b, id);
    s.modifier = Modifier::hp(Fp::from(-1), ptr);
    assert!(!b.run_actions(&filter, None, BUFF, &mut s));
    s.modifier = Modifier::zero_hp(Fp::from(-1), ptr);
    assert!(b.run_actions(&filter, None, BUFF, &mut s));
    s.modifier.set_value(Fp::from(0));
    assert!(!b.run_actions(&filter, None, BUFF, &mut s));
}
